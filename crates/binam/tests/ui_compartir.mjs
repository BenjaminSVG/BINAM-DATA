// Informes compartidos en una carpeta: aviso, publicar, abrir desde otra persona, conflictos, historial y recuperar.
// node ui_compartir.mjs <url>   (un solo servidor: «la otra persona» es el mismo programa abriendo la carpeta)
// BINAM_DATA_DIR y BINAM_UI_LOG_DIR apuntan a los datos y logs aislados del servidor, si están disponibles.
import { createRequire } from "node:module";
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";
const carpeta = mkdtempSync(join(tmpdir(), "binam-ui-compartir-"));
const protegidas = ["es", "en"].map((idioma) => ({
  idioma, ruta: mkdtempSync(join(tmpdir(), "binam-ui-protegida-")),
}));
const secretos = [];
const limpiar = (s) => secretos.reduce((r, secreto) => r.replaceAll(secreto, "[oculta]"), String(s));
const sinSecretos = (contenido) => secretos.every((s) => !contenido.includes(s));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* sin almacenamiento */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
const consola = [];
p.on("console", (m) => consola.push(m.text()));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
await p.goto(url);
await p.waitForSelector("#menutabs .mt");

const modal = () => p.locator(".mdl-modal");
const texto = () => modal().innerText();
const cerrado = () => p.waitForFunction(() => !document.querySelector(".mdl-modal"));
const act = async (a) => {
  await p.click('.rbtn[data-act="menuCompartido"]');
  await p.click(`[data-comp="${a}"]`);
};
const toast = (re) => p.waitForFunction((s) => new RegExp(s).test(document.querySelector("#toast").textContent), re.source);
const medida = () => p.evaluate(async () => (await api("GET", "/api/project")).measures.Compartida?.expression);
const poner = (e) => p.evaluate(async (expression) => {
  await api("POST", "/api/measures", { home: S.model.tables[0].name, name: "Compartida", expression });
  await loadAll();
}, e);
// si sale «¿quiere descartar los cambios?», se descartan
const sinGuardar = () => p.evaluate(() => { GDX.dirty.on = false; PQ.dirty = false; });
const elegirCarpeta = async (ruta = carpeta) => {
  const d = p.getByRole("dialog", { name: /Buscar carpeta|Browse for folder/ });
  await d.locator("input").fill(ruta);
  await d.locator("button.primary").click();
};
const limpiarToast = () => p.evaluate(() => (document.querySelector("#toast").textContent = ""));
const publicar = async (autor, comentario, publicado = /Cambios publicados/) => {
  await p.fill("#comp-autor", autor);
  await p.fill("#comp-comentario", comentario);
  await limpiarToast();
  await p.click("#comp-publicar");
  await toast(publicado);
  const aviso = p.locator("#comp-quitado");
  if (await aviso.isVisible()) await modal().locator(".md-f button").click();
};
const versiones = () => { try { return readdirSync(join(carpeta, "versiones")).filter((f) => f.endsWith(".json")).length; } catch { return 0; } };
const proyecto = () => p.evaluate(() => api("GET", "/api/project"));
const cargar = (d) => p.evaluate(async (doc) => { await api("POST", "/api/project", doc); await loadAll(); }, d);
const campoClave = p.locator("#comp-contrasena");
const abrir = async (ruta) => {
  await sinGuardar();
  await limpiarToast();
  await act("abrirCompartido");
  await elegirCarpeta(ruta);
};
const crearProtegida = async (ruta) => {
  await act("compartir");
  await p.check("#comp-proteger");
  await p.click("#comp-elegir");
  await elegirCarpeta(ruta);
  await campoClave.waitFor();
};
const idiomaOscuro = async (idioma) => {
  await p.evaluate((lang) => {
    localStorage.setItem("binam.lang", lang);
    localStorage.setItem("binam.ui-theme", "dark");
  }, idioma);
  await p.reload();
  await p.waitForFunction((lang) => I18N.lang === lang && document.documentElement.dataset.uiTheme === "dark", idioma);
  await p.waitForSelector('.rbtn[data-act="menuCompartido"]');
};
const archivos = (ruta) => readdirSync(ruta, { withFileTypes: true }).flatMap((entrada) => {
  const archivo = join(ruta, entrada.name);
  if (entrada.isDirectory()) return archivos(archivo);
  return entrada.isFile() ? [archivo] : [];
});

async function probarProtegida({ idioma, ruta }) {
  const es = idioma === "es";
  const publicado = es ? /Cambios publicados/ : /Changes published/;
  const abierto = es ? /Informe compartido abierto/ : /Shared report opened/;
  const primera = "primera-" + randomBytes(12).toString("hex");
  const segunda = "segunda-" + randomBytes(12).toString("hex");
  const base = es ? "10" : "20";
  const nueva = es ? "11" : "21";
  const original = await proyecto();
  const prefijo = idioma + " oscuro: ";

  await idiomaOscuro(idioma);
  await poner(base);
  await crearProtegida(ruta);
  await campoClave.fill("corta");
  await p.click("#comp-desbloquear");
  check((es ? /al menos 12/ : /at least 12/).test(await texto()), prefijo + "valida la longitud");
  await p.click("#comp-cancelar");
  await cerrado();
  check(readdirSync(ruta).length === 0, prefijo + "cancelar la creación deja vacía la carpeta");

  await crearProtegida(ruta);
  let clave;
  if (es) {
    await p.click("#comp-generar");
    clave = await campoClave.inputValue();
    check(/^[a-f0-9]{32}$/.test(clave) && (await campoClave.getAttribute("type")) === "text", prefijo + "genera y muestra la contraseña");
  } else {
    clave = randomBytes(18).toString("base64");
    await campoClave.fill(clave);
    check((await campoClave.getAttribute("type")) === "password", prefijo + "oculta la contraseña escrita");
  }
  secretos.push(clave);
  await p.click("#comp-desbloquear");
  await publicar("Ana", primera, publicado);
  const copia = await proyecto();
  check(sinSecretos(JSON.stringify(copia)), prefijo + "el informe publicado conserva el vínculo sin la contraseña");
  await poner(nueva);
  await act("publicarCambios");
  await publicar("Beto", segunda, publicado);
  check(readdirSync(join(ruta, "versiones-cifradas")).length === 2
    && !existsSync(join(ruta, "versiones")) && !existsSync(join(ruta, "objetos"))
    && archivos(ruta).every((f) => ![primera, segunda, "Compartida"].some((s) => readFileSync(f).includes(s))),
  prefijo + "publica versiones y objetos sin contenido legible");

  await cargar(copia);
  await limpiarToast();
  await act("traerCambios");
  await p.click("#comp-usar");
  await toast(es ? /Cambios traídos/ : /Changes received/);
  check((await medida()) === nueva, prefijo + "traer cambios actualiza el informe");

  // El servidor conserva una sola carpeta desbloqueada. Vincular otra obliga a pedir la clave al reabrir.
  const otra = mkdtempSync(join(tmpdir(), "binam-ui-protegida-"));
  try {
    await crearProtegida(otra);
    const claveOtra = randomBytes(18).toString("base64");
    secretos.push(claveOtra);
    await campoClave.fill(claveOtra);
    await p.click("#comp-desbloquear");
    await p.waitForSelector("#comp-publicar");
    await p.click("#comp-cancelar");
    await cerrado();
    await cargar(original);
    const antes = await medida();

    await abrir(ruta);
    await campoClave.waitFor();
    check((es ? /Abrir carpeta protegida/ : /Open protected folder/).test(await texto()), prefijo + "reabrir solicita la contraseña");
    await campoClave.fill(claveOtra);
    await p.click("#comp-cancelar");
    await cerrado();
    check((await medida()) === antes, prefijo + "cancelar conserva el informe");

    await abrir(ruta);
    check((await campoClave.inputValue()) === "", prefijo + "el diálogo vuelve vacío");
    await campoClave.fill(claveOtra);
    await p.click("#comp-desbloquear");
    await toast(es ? /contraseña es incorrecta/ : /password is incorrect/);
    check((await medida()) === antes, prefijo + "la contraseña errónea conserva el informe");

    await abrir(ruta);
    await campoClave.fill(clave);
    await p.click("#comp-desbloquear");
    await toast(abierto);
    check((await medida()) === nueva, prefijo + "reabre con la contraseña correcta");
    check(sinSecretos(JSON.stringify(await proyecto())), prefijo + "el informe reabierto no contiene contraseñas");

    await act("historialCompartido");
    await p.waitForSelector("#comp-historial");
    const historial = await texto();
    check((es ? /Historial/ : /History/).test(historial) && historial.includes(primera)
      && historial.includes(segunda) && (await p.locator(".comp-recuperar").count()) === 2,
    prefijo + "el historial muestra las dos publicaciones");
    await p.click("#comp-hecho");
    await cerrado();
    check(archivos(otra).every((f) => sinSecretos(readFileSync(f))), prefijo + "la segunda carpeta tampoco guarda contraseñas");
  } finally {
    rmSync(otra, { recursive: true, force: true });
  }
}

try {
  check(!(await p.evaluate(async () => (await api("GET", "/api/compartir")).vinculado)), "compartir empieza apagado");
  await poner("1");

  // 1938 px al 125 %: la cinta no cabe holgada, pero ningún botón de Inicio se queda sin texto
  for (const width of [1550, 1536]) {
    await p.setViewportSize({ width, height: 830 });
    await p.waitForTimeout(400);
    const mudos = await p.evaluate(() => [...document.querySelectorAll("#ribbon .rbtn .lb")].filter((x) => x.getBoundingClientRect().width < 2 || getComputedStyle(x).fontSize === "0px").map((x) => x.parentElement.getAttribute("aria-label")));
    check(!mudos.length, "a " + width + " px ningún botón de Inicio pierde el texto " + mudos.join(", "));
  }
  await p.setViewportSize({ width: 1600, height: 1000 });

  await act("compartir");
  check(/verá los datos de las tablas, incluidas las columnas sensibles/.test(await texto()) && /no se detecta/.test(await texto()), "antes de compartir avisa de quién verá los datos y de lo que no se detecta");
  await p.click("#comp-cancelar");
  await cerrado();
  check(versiones() === 0, "cancelar el aviso no escribe nada");

  await act("compartir");
  await p.click("#comp-elegir");
  await elegirCarpeta();
  await p.waitForSelector("#comp-publicar");
  await publicar("Ana", "primera <img src=x onerror=alert(1)>");
  check(versiones() === 1, "compartir publica la primera versión");

  // otra persona: abre la carpeta, cambia la medida y publica
  await sinGuardar();
  await p.click('#menutabs .mt:has-text("Archivo")');
  await p.click('.rbtn[data-act="abrirCompartido"]');
  await elegirCarpeta();
  await toast(/Informe compartido abierto/);
  check((await medida()) === "1", "abrir desde la carpeta trae el informe publicado");
  const ana = await p.evaluate(async () => (await api("GET", "/api/project")));
  await p.click('#menutabs .mt:has-text("Inicio")');
  await poner("2");
  await act("publicarCambios");
  await publicar("Beto", "cambio de Beto");
  check(versiones() === 2, "la otra persona publica encima");

  // una ventana que aún tiene delante el informe anterior no puede escribir sobre este
  const vieja = await p.evaluate(async () => (await fetch("/api/report?serial=" + (S.serial - 1), { method: "PUT", body: '{"pages":[]}' })).status);
  check(vieja === 409, "una ventana atrasada no pisa el informe (" + vieja + ")");

  // vuelve la copia de Ana, con su propio cambio en la misma medida
  await p.evaluate(async (d) => { await api("POST", "/api/project", d); await loadAll(); }, ana);
  await poner("3");
  await act("publicarCambios");
  await p.waitForSelector("#comp-usar");
  check((await texto()).includes(carpeta), "reabrir el informe pide aceptar su carpeta antes de usarla");
  await p.click("#comp-usar");
  await p.fill("#comp-autor", "Ana");
  await p.click("#comp-publicar");
  await p.waitForSelector("#comp-traer");
  check(/Tráelos antes de publicar/.test(await texto()) && versiones() === 2, "con cambios sin traer no se publica");
  await p.click("#comp-traer");
  await p.waitForSelector(".comp-conflicto");
  check((await p.locator(".comp-conflicto legend").first().innerText()).includes("Medida «Compartida»"), "el conflicto nombra el objeto");
  await p.click("#comp-resolver");
  check(/Falta elegir/.test(await texto()) && (await medida()) === "3", "sin elegir no se pisa nada");
  await p.check('.comp-conflicto input[value="suyo"]');
  await p.click("#comp-resolver");
  await toast(/Cambios traídos/);
  check((await medida()) === "2", "elegir «suyo» trae su versión");

  await act("historialCompartido");
  await p.waitForSelector("#comp-historial");
  check((await p.locator(".comp-recuperar").count()) === 2 && /Ana/.test(await texto()) && /cambio de Beto/.test(await texto()), "el historial lista autor y comentario");
  check((await p.locator("#comp-historial img").count()) === 0, "un comentario recibido se pinta como texto");
  check((await p.locator(".mdl-modal #comp-cancelar").count()) === 0, "Historial solo tiene Aceptar");
  await sinGuardar();
  await p.locator("#comp-historial tr", { hasText: "primera" }).locator(".comp-recuperar").click();
  await toast(/Versión recuperada/);
  check((await medida()) === "1", "recuperar devuelve el contenido de esa versión");
  await act("publicarCambios");
  await publicar("Ana", "vuelvo a la primera");
  check(versiones() === 3, "la versión recuperada se publica como una nueva");

  // lo que se quita se cuenta en llano, diciendo primero que sí se publicó
  await p.evaluate(async () => { S.model = await api("POST", "/api/queries", { name: "Ventas", m: 'let Origen = "C:\\Users\\ana\\ventas.csv" in Origen', load: false }); });
  await act("publicarCambios");
  await p.click("#comp-publicar"); // sin «publicar()»: cierra el aviso que hay que mirar
    await p.waitForSelector("#comp-quitado", { timeout: 8000 });
  const aviso = await texto();
  check(/Cambios publicados/.test(aviso) && aviso.indexOf("ya están en la carpeta compartida") < aviso.indexOf("Consulta «Ventas»") && !/queries\[|\.m:|load:/.test(aviso), "dice que se publicó y explica en llano lo que se quitó");
  check((await p.locator(".mdl-modal .md-f button").allInnerTexts()).join("|") === "Aceptar", "ese aviso solo tiene Aceptar");
  await p.click(".mdl-modal .md-f button");

  for (const f of readdirSync(join(carpeta, "objetos"))) {
    if (readFileSync(join(carpeta, "objetos", f), "utf8").includes("compartido\":")) { check(false, "el vínculo local no se publica"); break; }
  }
  const anonimo = await b.newContext();
  const sinToken = await anonimo.request.get(new URL("/api/compartir", url).href);
  check(sinToken.status() === 401, "sin token, 401 (" + sinToken.status() + ")");
  await anonimo.close();
  const grande = await p.evaluate(async () => (await fetch("/api/compartir/abrir", { method: "POST", body: " ".repeat(9 << 20) })).status);
  check(grande === 413, "cuerpo demasiado grande, 413 (" + grande + ")");

  for (const protegida of protegidas) await probarProtegida(protegida);
  await abrir(carpeta);
  await toast(/Shared report opened/);
  check((await medida()) === "1", "en oscuro: reabre la carpeta sin proteger sin pedir contraseña");
} catch (e) {
  check(false, "excepción: " + limpiar(e.message).split("\n").slice(0, 14).join(" / "));
}
try {
  if (secretos.length) {
    check(sinSecretos(await p.evaluate(() => JSON.stringify(localStorage))), "localStorage sin contraseñas");
    check(sinSecretos(JSON.stringify(await proyecto())), "informe sin contraseñas");
    check(sinSecretos([...consola, ...errors].join("\n")), "consola del navegador sin contraseñas");
    const revisar = (rutas) => rutas.filter((ruta) => ruta && existsSync(ruta))
      .flatMap(archivos).every((f) => sinSecretos(readFileSync(f)));
    check(revisar([carpeta, ...protegidas.map(({ ruta }) => ruta)]), "carpetas compartidas sin contraseñas");
    if (process.env.BINAM_DATA_DIR) check(revisar([process.env.BINAM_DATA_DIR]), "datos locales del servidor sin contraseñas");
    if (process.env.BINAM_UI_LOG_DIR) check(revisar([process.env.BINAM_UI_LOG_DIR]), "logs del servidor sin contraseñas");
  }
} finally {
  check(!errors.length, "sin errores de página " + limpiar(errors.slice(0, 2).join(" | ")));
  await b.close();
  for (const ruta of [carpeta, ...protegidas.map(({ ruta }) => ruta)]) rmSync(ruta, { recursive: true, force: true });
}
console.log(`ui_compartir: ${pass} passed, ${fail} failed`);
