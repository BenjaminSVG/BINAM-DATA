import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", output = "."] = process.argv.slice(2);
const shots = path.join(output, "oscuro");
fs.mkdirSync(shots, { recursive: true });

const browser = await chromium.launch({ channel: "msedge", headless: true });
let pass = 0, fail = 0;
function check(ok, message) {
  console.log((ok ? "PASS " : "FAIL ") + message);
  ok ? pass++ : fail++;
  if (!ok) process.exitCode = 1;
}

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: "light" });
  await context.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const p = await context.newPage();
  const errors = [];
  p.on("pageerror", (error) => errors.push(error.message));
  p.on("console", (message) => {
    if (/content security policy/i.test(message.text())) errors.push(message.text());
  });
  const button = p.getByRole("button", { name: "Tema", exact: true });
  const palette = () => p.evaluate(() => getComputedStyle(document.documentElement).colorScheme);
  const background = (selector) => p.locator(selector).first().evaluate((el) => getComputedStyle(el).backgroundColor);
  const shot = (name) => p.screenshot({ path: path.join(shots, name + ".png") });
  async function choose(name) {
    await button.click();
    await p.getByRole("radio", { name, exact: true }).check();
    await p.keyboard.press("Escape");
  }

  async function lightColor(selector, property, expected) {
    const actual = await p.locator(selector).first().evaluate((el, key) => getComputedStyle(el).getPropertyValue(key), property);
    check(actual === expected, `Claro: ${selector} ${property} = ${actual} (original: ${expected})`);
  }

  async function contrast(selector) {
    const locator = p.locator(selector).first();
    await locator.waitFor();
    // El arranque vuelve a montar la cinta: un nodo ya desconectado no tiene estilos, así que se vuelve a buscar.
    let ratio = null;
    for (let i = 0; i < 20 && ratio === null; i++) ratio = await locator.evaluate((el) => {
      if (!el.isConnected) return null;
      function rgba(text) {
        return text.match(/[\d.]+/g).map(Number);
      }
      function blend(front, back) {
        const alpha = front[3] ?? 1;
        return back.map((value, index) => front[index] * alpha + value * (1 - alpha));
      }
      function luminance(rgb) {
        return rgb.map((channel) => {
          const value = channel / 255;
          return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
        }).reduce((sum, value, index) => sum + value * [0.2126, 0.7152, 0.0722][index], 0);
      }
      const ancestors = [];
      for (let current = el; current; current = current.parentElement) ancestors.unshift(current);
      const bg = ancestors.reduce((base, item) => blend(rgba(getComputedStyle(item).backgroundColor), base), [255, 255, 255]);
      const fg = blend(rgba(getComputedStyle(el).color), bg);
      const a = luminance(bg), b = luminance(fg);
      return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    });
    check(ratio >= 4.5, `${selector} · contraste ${ratio.toFixed(2)}:1`);
  }

  await p.goto(url);
  await p.waitForFunction(() => typeof S !== "undefined" && S.report);
  check(await palette() === "light", "Inicio con sistema claro");
  const previousReport = await p.waitForFunction(() => S.report);
  await p.locator('#menutabs [data-tab="Archivo"]').click();
  await p.locator('[data-act="sample"]').click();
  await p.waitForFunction((previous) => S.report !== previous, previousReport);
  // Every var() without fallback in the web sources (CSS files and CSS written by JS) must exist in light mode.
  const web = new URL("../web/", import.meta.url);
  const used = new Set();
  const elementScoped = ["--zc", "--pbi-hover-fill", "--pbi-hover-color"]; // set by JS on the element itself
  for (const file of fs.readdirSync(web).filter((name) => /\.(css|js|html)$/.test(name) && name !== "legal.html")) {
    for (const match of fs.readFileSync(new URL(file, web), "utf8").matchAll(/var\(\s*(--[\w-]+)\s*\)/g)) used.add(match[1]);
  }
  const missing = await p.evaluate((names) => {
    const styles = getComputedStyle(document.documentElement);
    return names.filter((name) => !styles.getPropertyValue(name).trim());
  }, [...used].filter((name) => !elementScoped.includes(name)));
  check(used.size > 0 && missing.length === 0, `Claro: variables sin definir [${missing.join(", ")}]`);
  await lightColor(".statusbar", "background-color", "rgb(243, 242, 241)");
  await p.evaluate(() => toast("Aviso", true));
  await p.locator("#toast").evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  await lightColor("#toast", "background-color", "rgb(164, 38, 44)");
  await p.locator('#leftnav [data-view="data"]').click();
  await lightColor("#datapreview th", "background-color", "rgb(243, 242, 241)");
  await p.locator('#leftnav [data-view="model"]').click();
  const relation = p.locator(".mlines .rel").first();
  await relation.evaluate((el) => el.classList.add("hov"));
  await lightColor(".mlines .rel.hov path.rline", "stroke", "rgb(16, 124, 16)");
  await lightColor(".mlines .rel.hov .rarrow", "fill", "rgb(16, 124, 16)");
  await lightColor(".ix-mm", "background-color", "rgba(255, 255, 255, 0.92)");
  await p.locator('#leftnav [data-view="dax"]').click();
  await p.locator("#dax-editor").fill('EVALUATE ROW("Total", 42)');
  await lightColor(".dx-kw", "color", "rgb(0, 0, 255)");
  await lightColor(".dx-fn", "color", "rgb(121, 94, 38)");
  await lightColor(".dx-str", "color", "rgb(163, 21, 21)");
  await lightColor("#dax-run .tri", "border-left-color", "rgb(255, 255, 255)");
  await lightColor("#dax-run", "background-color", "rgb(17, 120, 101)");
  await p.locator('#leftnav [data-view="pq"]').click();
  await lightColor("#view-pq", "background-color", "rgb(255, 255, 255)");
  await p.locator('#leftnav [data-view="report"]').click();
  const canvas = await background("#canvas");
  check(await background("#canvaswrap") === "rgb(230, 230, 230)", "El margen conserva el fondo gris en claro");
  await choose("Oscuro");
  check(await palette() === "dark", "Oscuro se aplica desde la barra de título");
  await p.reload();
  await button.waitFor();
  check(await palette() === "dark", "Oscuro persiste al recargar");
  await button.click();
  check(await p.getByRole("radio", { name: "Oscuro" }).isChecked(), "El menú marca la opción guardada");
  await contrast("#ui-theme-options legend");
  await shot("01-tema");
  await p.keyboard.press("Escape");
  await p.waitForFunction(() => typeof S !== "undefined" && S.report);
  await p.locator("#canvas .visual").first().waitFor();
  check(await background("#canvas") === canvas, "El fondo del informe conserva su color");
  check(await background("#canvaswrap") === "rgb(255, 255, 255)", "El margen del informe es blanco en oscuro");
  check(await p.locator("#canvas").evaluate((el) => getComputedStyle(el).colorScheme) === "light", "Los controles del lienzo conservan el esquema claro");
  await contrast("#projname");
  await contrast("#menutabs .mt.on");
  await contrast("#pane-viz .phead h2");
  await contrast("#st-left");
  await shot("02-informe");

  const views = [
    ["data", "#datapreview th", "#datapreview td", "03-datos"],
    ["model", ".mcard", ".mc-h", "04-modelo"],
    ["dax", ".dx-kw", "#dax-run", "05-dax"],
    ["tmdl", "#tmdl-text", ".tm-bar button", "06-tmdl"],
    ["pq", ".pq-title", ".pq-step.on", "07-consultas"],
  ];
  for (const [view, primary, secondary, name] of views) {
    await p.locator(`#leftnav [data-view="${view}"]`).click();
    if (view === "dax") {
      await p.locator("#dax-editor").fill('EVALUATE ROW("Total", 42)');
      await p.locator("#dax-run").click();
      await contrast(".dax-grid td");
    }
    if (view === "pq") {
      await p.locator('#view-pq #pq-rib .rbtn[data-l*="Especificar"]').click();
      await p.locator(".pq-enter tbody input").first().fill("x");
      await p.locator(".pq-dlg [data-ok]").click();
      await contrast("#pq-grid td");
    }
    await contrast(primary);
    await contrast(secondary);
    if (view === "model") {
      check(await background(".ix-mm") === await background(".mcard"), "El minimapa usa la superficie oscura del modelo");
    }
    await shot(name);
  }

  await p.locator('#leftnav [data-view="report"]').click();
  await p.locator('#menutabs [data-tab="Inicio"]').click();
  await p.locator('.rbtn[data-act="getdata"]').click();
  await contrast(".mdl-menu button");
  await p.locator(".mdl-menu button", { hasText: /^Más…$/ }).click();
  await contrast(".mdl-modal .gd-sb.on");
  await contrast(".mdl-modal .gd-card");
  await shot("08-obtener-datos");
  await p.keyboard.press("Escape");
  await p.evaluate(() => toast("No se pudo completar la operación", true));
  await p.locator("#toast").waitFor();
  await p.waitForFunction(() => getComputedStyle(document.getElementById("toast")).opacity === "1");
  await contrast("#toast");
  await shot("09-aviso");

  await p.evaluate(() => M5.pdf({ noPrint: true }));
  await p.emulateMedia({ media: "print" });
  check(await background("body") === "rgb(255, 255, 255)", "Fondo de impresión blanco con la interfaz oscura");
  check(await p.locator("#printroot").evaluate((el) => getComputedStyle(el).colorScheme) === "light", "Impresión conserva el esquema claro");
  await p.emulateMedia({ media: "screen" });
  await p.evaluate(() => M5.endPdf());

  // Texto guía del lienzo vacío sobre un fondo de página configurado (oscuro y claro), con la interfaz oscura.
  await p.locator('#leftnav [data-view="report"]').click();
  await p.evaluate(() => addPage());
  for (const color of ["#101010", "#fde2ca"]) {
    await p.evaluate((c) => { page().bg = { color: c }; renderAll(); }, color);
    await p.locator("#emptypage h2").waitFor();
    const ratio = await p.evaluate(() => {
      const lum = (css) => css.match(/[\d.]+/g).slice(0, 3).map((v) => v / 255).map((v) => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
      const a = lum(getComputedStyle(document.querySelector("#emptypage h2")).color), b = lum(getComputedStyle(document.querySelector("#canvas")).backgroundColor);
      return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    });
    check(ratio >= 4.5, `texto guía sobre ${color}: contraste ${ratio.toFixed(2)}:1`);
  }

  await choose("Claro");
  await p.emulateMedia({ colorScheme: "dark" });
  await p.reload();
  check(await palette() === "light", "Claro persiste con sistema oscuro");
  await choose("Valor predeterminado del sistema");
  check(await palette() === "dark", "El modo del sistema adopta oscuro");
  await p.emulateMedia({ colorScheme: "light" });
  await p.waitForFunction(() => document.documentElement.dataset.uiTheme === "light");
  check(await palette() === "light", "El modo del sistema reacciona en la sesión");
  await p.emulateMedia({ colorScheme: "dark" });
  await p.reload();
  check(await palette() === "dark", "El modo del sistema persiste al recargar");
  check(errors.length === 0, `Sin errores de JavaScript ni de CSP (${errors.join("; ")})`);
} catch (error) {
  check(false, error.stack);
} finally {
  await browser.close();
  console.log(`${pass} passed, ${fail} failed`);
}
