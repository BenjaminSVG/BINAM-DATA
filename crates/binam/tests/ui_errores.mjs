// Informe de errores (docs/PLAN-ERRORES.md, «Seguridad»). El servidor corre con BINAM_NO_BROWSER=1 (nunca abre el navegador)
// y una carpeta de datos propia (BINAM_TEST_DATOS).
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
const datos = process.env.BINAM_TEST_DATOS;
if (!datos) throw new Error("falta BINAM_TEST_DATOS (lo pone oracle/verify_native.ps1)");
const registro = path.join(datos, "errores.log");
const DESTINO = "https://github.com/BenjaminSVG/BINAM-DATA/issues/new?title=";

let passed = 0, failed = 0;
const check = (ok, name) => { ok ? passed++ : failed++; console.log(`${ok ? "PASS" : "FAIL"} ${name}`); };
const browser = await chromium.launch({ channel: "msedge", headless: true });
const externas = [];

async function abrirPagina({ idioma, cierre } = {}) {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 }, permissions: ["clipboard-read", "clipboard-write"] });
  const page = await context.newPage();
  context.on("request", (r) => { if (!r.url().startsWith(url) && !/^(data|blob):/.test(r.url())) externas.push(r.url()); });
  context.on("page", (p) => externas.push("ventana nueva " + p.url()));
  if (idioma) await page.addInitScript((i) => localStorage.setItem("binam.lang", i), idioma);
  const vistos = [];
  page.on("request", (r) => { if (r.url().endsWith("/api/errores/visto")) vistos.push(1); });
  if (cierre) await page.route("**/api/errores", (r) => r.fulfill({ json: { entradas: 1, cierre: true } }));
  await page.goto(url);
  await page.locator("#startup-splash").waitFor({ state: "detached" });
  return { page, context, vistos };
}
const dialogo = (page) => page.locator(".mdl-modal .err-box");
async function informar(page) {
  await page.getByRole("tab", { name: /^(Ayuda|Help)$/ }).click();
  await page.locator('[data-act="errorReport"]').click();
  await dialogo(page).waitFor();
}
const vista = (page) => dialogo(page).locator(".err-texto");
const esperarTexto = async (page, trozo) => {
  await page.waitForFunction((t) => document.querySelector(".err-texto")?.textContent.includes(t), trozo);
  return vista(page).textContent();
};
const anotados = () => (fs.existsSync(registro) ? fs.readFileSync(registro, "utf8") : "");

try {
  fs.rmSync(registro, { force: true });
  const { page, context } = await abrirPagina();

  // errores reales de la interfaz con secretos en el mensaje
  const secretos = ["hunter2", "Ventas_Secretas", "nominas.xlsx", "Sueldos[Importe]"];
  await page.evaluate((s) => {
    const m = s.join(" ");
    setTimeout(() => { window.tr({ toString: () => m }); }); // falla dentro de i18n.js
    setTimeout(() => { throw new Error(m + "\n    at " + location.origin + "/app.js:31337"); });
    Promise.reject(new Error(m));
    Promise.reject(m);
  }, secretos);
  for (let i = 0; i < 50 && !/i18n\.js:\d+/.test(anotados()); i++) await page.waitForTimeout(100);
  check(/\|js-error\|i18n\.js:\d+/.test(anotados()), "un fallo de la interfaz queda anotado con su script y línea");
  check(secretos.every((s) => !anotados().includes(s)) && !anotados().includes("31337"), "el registro no guarda mensajes ni ubicaciones del mensaje");

  // registro manipulado a mano: texto no fiable
  fs.appendFileSync(registro, "<img src=x onerror=window.inyectado=1>\n2026-01-01 00:00Z|0.1.0|1|js-error|secreto.js:1\n");
  await informar(page);
  let texto = await esperarTexto(page, "Binam Data 0.1.0");
  check(/i18n\.js:\d+/.test(texto) && secretos.every((s) => !texto.includes(s)), "el informe lleva la ubicación y ningún dato hostil");
  check(!texto.includes("<img") && !texto.includes("secreto") && (await vista(page).locator("*").count()) === 0 && !(await page.evaluate(() => window.inyectado)), "el registro se muestra como texto, sin HTML ni líneas ajenas");

  const desc = "Ayuda @octocat & \"comillas\" ``` fin";
  await dialogo(page).locator(".err-desc").fill(desc);
  texto = await esperarTexto(page, "@octocat");
  check(texto.startsWith("````text\n") && texto.endsWith("\n````"), "lo escrito va dentro de un bloque de código que no puede romper");

  await dialogo(page).getByRole("button", { name: "Copiar", exact: true }).click();
  await dialogo(page).getByText("Copiado al portapapeles.").waitFor();
  check((await page.evaluate(() => navigator.clipboard.readText())).replace(/\r\n/g, "\n") === texto, "«Copiar» copia exactamente el texto visto");

  const [envio] = await Promise.all([
    page.waitForResponse("**/api/errores/abrir"),
    dialogo(page).getByRole("button", { name: "Abrir en GitHub" }).click(),
  ]);
  const enlace = (await envio.json()).url || "";
  const partes = new URL(enlace || "http://x");
  check(enlace.startsWith(DESTINO) && [...partes.searchParams.keys()].join() === "title", "el enlace es el destino fijo y no lleva el informe");
  await dialogo(page).getByText("Informe copiado y GitHub abierto.").waitFor();
  check((await page.evaluate(() => navigator.clipboard.readText())).replace(/\r\n/g, "\n") === texto, "«Abrir en GitHub» deja el informe copiado para pegarlo");
  check(Object.keys(envio.request().postDataJSON()).join() === "idioma", "la interfaz no envía destino, rutas ni texto al abrir");

  // token y origen
  const cuerpo = { method: "POST", body: "{}" };
  check((await fetch(url + "/api/errores/abrir", cuerpo)).status === 401, "sin token: 401");
  check((await page.request.post(url + "/api/errores/borrar", { headers: { Origin: "http://evil.example" }, data: {} })).status() === 403, "desde otro origen: 403");
  const colado = await page.evaluate(async () => (await fetch("/api/errores/abrir", { method: "POST", body: JSON.stringify({ url: "file:///C:/Windows/win.ini", texto: "x" }) })).json().then((j) => j.url));
  check(!colado.includes("file:") && colado.startsWith(DESTINO), "un destino propuesto por la página se ignora");

  await dialogo(page).getByRole("button", { name: "Borrar registro" }).click();
  await esperarTexto(page, "No hay errores anotados.");
  check(!fs.existsSync(registro), "«Borrar registro» elimina el archivo");
  await dialogo(page).getByRole("button", { name: "Cerrar", exact: true }).last().click();
  check((await dialogo(page).count()) === 0, "se cierra");
  await context.close();

  const c = await abrirPagina({ cierre: true });
  await dialogo(c.page).waitFor();
  check((await dialogo(c.page).textContent()).includes("se cerró de forma inesperada"), "tras un cierre inesperado se ofrece el informe");
  await c.page.waitForTimeout(200);
  check(c.vistos.length === 1, "la oferta se marca como vista");
  await c.context.close();

  const en = await abrirPagina({ idioma: "en" });
  await informar(en.page);
  check((await esperarTexto(en.page, "Binam Data")).includes("No errors recorded.") && (await en.page.getByRole("button", { name: "Open in GitHub" }).count()) === 1, "en inglés, el diálogo y el informe");
  await en.context.close();

  check(externas.length === 0, "no se pide nada fuera del servidor local ni se abre otra ventana " + externas.join(" "));
} finally {
  await browser.close();
}
console.log(`ui_errores : ${passed} pasados, ${failed} fallados`);
process.exit(failed ? 1 : 0);
