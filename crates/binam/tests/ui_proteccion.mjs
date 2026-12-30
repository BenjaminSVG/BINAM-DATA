// Proteger el .binam con contraseña: poner, guardar cifrado, avisar al exportar, abrir, cambiar y quitar. es/en y modo oscuro.
// node ui_proteccion.mjs <url> [carpeta de capturas]
import { createRequire } from "node:module";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";
const shots = process.argv[3];
const dir = mkdtempSync(join(tmpdir(), "binam-ui-proteccion-"));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

const b = await chromium.launch({ channel: "msedge", headless: true });
const errors = [];

for (const [lang, tema] of [["es", "light"], ["en", "dark"]]) {
  const T = lang === "es"
    ? { poner: "Proteger con contraseña", cambiar: "Cambiar o quitar contraseña", indicador: "Protegido con contraseña", corta: /al menos 12/, distinta: /no coinciden/, mala: /incorrecta/, exportar: /saldrá sin cifrar/, perder: /no se puede recuperar/ }
    : { poner: "Protect with password", cambiar: "Change or remove password", indicador: "Password protected", corta: /at least 12/, distinta: /do not match/, mala: /password is wrong/, exportar: /will not be encrypted/, perder: /cannot be recovered/ };
  const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true, permissions: ["clipboard-read", "clipboard-write"] });
  await ctx.addInitScript(([l, t]) => { localStorage.setItem("binam.privacy.accepted", "1"); localStorage.setItem("binam.lang", l); localStorage.setItem("binam.ui-theme", t); }, [lang, tema]);
  const p = await ctx.newPage();
  p.on("pageerror", (e) => errors.push(String(e)));
  const descargas = [];
  p.on("download", (d) => descargas.push(d));
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  await p.evaluate(async () => { await api("POST", "/api/import/sample", ""); await loadAll(); });
  const nota = (m) => `[${lang}] ${m}`;
  const dlg = p.locator("dialog.prot-dlg");
  const boton = () => p.locator('#ribbon .rbtn[data-act="proteger"]').first();
  const pulsar = async () => { await boton().click(); await dlg.waitFor(); };
  const protegido = () => p.evaluate(() => !!S.model.protegido);
  const descargaNueva = async (antes) => {
    for (let i = 0; i < 100 && descargas.length === antes; i++) await p.waitForTimeout(100);
    const d = descargas[antes];
    const destino = join(dir, `${lang}-${descargas.length}-${d.suggestedFilename()}`);
    await d.saveAs(destino);
    return { nombre: d.suggestedFilename(), texto: readFileSync(destino, "utf8"), destino };
  };
  const foto = async (n) => { if (shots) await p.screenshot({ path: join(shots, `proteccion-${lang}-${n}.png`) }); };

  await p.click('.rbtn[data-act="sensitivity"]');
  check(await p.locator(".mdl-menu button", { hasText: T.poner }).isVisible(), nota("está en el menú de Confidencialidad"));
  await p.keyboard.press("Escape");
  await p.locator("#menutabs .mt").first().click();
  check((await boton().getAttribute("aria-label")) === T.poner, nota("y como botón en Archivo, junto a Guardar como"));
  check(await p.locator("#st-prot").isHidden(), nota("sin indicador mientras no hay contraseña"));

  await pulsar();
  check(T.perder.test(await dlg.innerText()), nota("avisa de que no se puede recuperar"));
  await p.fill("#prot-nueva", "corta");
  await p.fill("#prot-repetida", "corta");
  await p.click("#prot-poner");
  check(T.corta.test(await dlg.locator(".prot-error").innerText()), nota("exige 12 caracteres"));
  await p.fill("#prot-nueva", "una contraseña larga");
  await p.fill("#prot-repetida", "otra contraseña larga");
  await p.click("#prot-poner");
  check(T.distinta.test(await dlg.locator(".prot-error").innerText()), nota("pide repetirla igual"));
  await p.click("#prot-generar");
  const clave = await p.inputValue("#prot-nueva");
  check(clave.length === 20 && clave === (await p.inputValue("#prot-repetida")), nota("genera una fuerte en los dos campos"));
  await p.click("#prot-copiar");
  await p.waitForFunction(() => document.querySelector(".prot-error").textContent);
  check((await p.evaluate(() => navigator.clipboard.readText())) === clave, nota("y la copia"));
  await foto("poner");
  const oscuro = await dlg.evaluate((d) => { const n = getComputedStyle(d).backgroundColor.match(/\d+/g).map(Number); return n[0] + n[1] + n[2] < 300; });
  check(oscuro === (tema === "dark"), nota("el diálogo sigue el tema " + tema));

  let antes = descargas.length;
  await p.click("#prot-poner");
  const cifrado = await descargaNueva(antes);
  check(/\.binam$/.test(cifrado.nombre) && JSON.parse(cifrado.texto).binam === "cifrado-proyecto", nota("al ponerla guarda el .binam cifrado"));
  check(!cifrado.texto.includes(clave) && !cifrado.texto.includes('"tables"') && !cifrado.texto.includes('"report"'), nota("sin contraseña ni texto del informe"));
  check((await protegido()) && (await p.locator("#st-prot").innerText()).includes(T.indicador), nota("indicador en la barra de estado"));
  check((await boton().getAttribute("aria-label")) === T.cambiar, nota("el botón pasa a cambiar o quitar"));
  check(!(await p.evaluate((c) => JSON.stringify([localStorage, sessionStorage]).includes(c) || location.href.includes(c), clave)), nota("la contraseña no queda en el navegador"));

  // exportar avisa
  antes = descargas.length;
  await p.evaluate(() => { saveFile("datos.csv", "text/csv", "a\r\n1\r\n"); });
  const aviso = p.locator("dialog.bd-dlg:not(.prot-dlg)");
  await aviso.waitFor();
  check(T.exportar.test(await aviso.innerText()), nota("exportar avisa de que sale sin cifrar"));
  await aviso.locator(".bd-no").click();
  await p.waitForTimeout(300);
  check(descargas.length === antes, nota("cancelar no exporta nada"));

  // abrir: contraseña mala, cancelar, buena
  const abrir = async (archivo) => {
    await p.evaluate(() => { GDX.dirty.on = false; PQ.dirty = false; });
    await p.setInputFiles("#file-open", archivo);
  };
  await p.evaluate(async () => { await api("POST", "/api/import/sample", ""); await loadAll(); await api("PUT", "/api/report", { ...S.report, title: "Abierto ahora" }); await loadAll(); });
  check(!(await protegido()) && (await p.locator("#st-prot").isHidden()), nota("abrir otro informe olvida la contraseña"));
  await abrir(cifrado.destino);
  await dlg.waitFor();
  await p.fill("#prot-clave", "contraseña equivocada");
  await p.click("#prot-abrir");
  await p.waitForFunction(() => document.querySelector(".prot-error")?.textContent);
  check(T.mala.test(await dlg.locator(".prot-error").innerText()), nota("contraseña incorrecta: error claro"));
  await foto("abrir");
  await p.click("#prot-cancelar");
  await dlg.waitFor({ state: "detached" });
  check((await p.evaluate(() => S.report.title)) === "Abierto ahora" && !(await protegido()), nota("cancelar no pierde el informe abierto"));

  const roto = join(dir, `${lang}-roto.binam`);
  writeFileSync(roto, JSON.stringify({ ...JSON.parse(cifrado.texto), m: 4000000000 }));
  await abrir(roto);
  await dlg.waitFor();
  await p.fill("#prot-clave", clave);
  await p.click("#prot-abrir");
  await p.waitForFunction(() => document.querySelector(".prot-error")?.textContent);
  check(!(await protegido()), nota("un archivo dañado u hostil no se abre"));
  await p.click("#prot-cancelar");

  await abrir(cifrado.destino);
  await dlg.waitFor();
  await p.fill("#prot-clave", clave);
  await p.click("#prot-abrir");
  await p.waitForFunction(() => S.model.protegido && S.report.title !== "Abierto ahora" && document.querySelector("#st-prot")?.hidden === false);
  check((await p.locator("#st-prot").isVisible()) && (await p.evaluate(() => S.report.title)) !== "Abierto ahora", nota("con la contraseña se abre"));

  // quitar pide confirmación
  await pulsar();
  await p.click("#prot-quitar");
  const confirmar = p.locator("dialog.bd-dlg:not(.prot-dlg)");
  await confirmar.waitFor();
  await confirmar.locator(".bd-no").click();
  check(await protegido(), nota("cancelar la confirmación mantiene la protección"));
  await pulsar();
  await p.click("#prot-quitar");
  antes = descargas.length;
  await confirmar.locator(".bd-si").click();
  const claro = await descargaNueva(antes);
  check(!(await protegido()) && !!JSON.parse(claro.texto).tables, nota("quitarla vuelve a guardar sin cifrar"));
  await ctx.close();
}

check(errors.length === 0, "sin errores de página " + errors.join(" | "));
await b.close();
rmSync(dir, { recursive: true, force: true });
console.log(`${pass} passed, ${fail} failed`);
