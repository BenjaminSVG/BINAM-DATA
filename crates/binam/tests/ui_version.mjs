import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
const browser = await chromium.launch({ channel: "msedge", headless: true });

async function escenario(estado, comprobar, nativo = {}) {
  const context = await browser.newContext();
  const page = await context.newPage();
  let busquedas = 0;
  let descargas = 0;
  let instalaciones = 0;
  let permisoGuardado;
  await page.addInitScript((nativo) => {
    window.__BINAM_NATIVE__ = { privacy: true, call: async () => nativo.coincide, ...nativo };
    window.ipc = { postMessage: (datos) => { window.cierre = JSON.parse(datos).op; } };
    const programar = window.setTimeout.bind(window);
    const cancelar = window.clearTimeout.bind(window);
    window.turnos = new Map();
    let id = -1;
    window.setTimeout = (fn, ms, ...args) => {
      if (ms < 3600000 || ms === undefined) return programar(fn, ms, ...args);
      window.turnos.set(id, { ms, fn });
      return id--;
    };
    window.clearTimeout = (id) => { if (!window.turnos.delete(id)) cancelar(id); };
  }, nativo);
  if (nativo.startup) {
    await page.route("**/api/import_pbip", (route) => route.fulfill({ json: { ok: true } }));
  }
  await page.route("**/api/version/*", async (route) => {
    estado.descargas ??= "https://github.com/BenjaminSVG/BINAM-DATA/releases/latest";
    const accion = route.request().url().split("/").pop();
    if (accion === "buscar") {
      busquedas++;
      if (route.request().postDataJSON().manual) estado.omitida = "";
    }
    if (accion === "permiso") {
      permisoGuardado = route.request().postDataJSON().check;
      estado.permiso = permisoGuardado;
      estado.modo = permisoGuardado ? route.request().postDataJSON().modo ?? "avisar" : "desactivadas";
    }
    if (accion === "modo") estado.modo = route.request().postDataJSON().modo;
    if (accion === "descargar") {
      descargas++;
      estado.fase = "descargando";
      estado.porcentaje = 37;
    }
    if (accion === "instalar") instalaciones++;
    if (accion === "omitir") estado.omitida = route.request().postDataJSON().version;
    if (accion === "recuperar") {
      await route.fulfill({ json: { file: "D:/datos/recuperado.binam", dirty: false } });
    } else {
      await route.fulfill({ json: estado });
    }
  });
  try {
    await page.goto(url);
    await comprobar(page, () => busquedas, () => permisoGuardado, () => ({ descargas, instalaciones }));
  } finally {
    await context.close();
  }
}

const disponible = { version: "0.1.1", notas: "<img src=x onerror=alert(1)>" };
const activa = { permiso: true, modo: "avisar", fase: "disponible", disponible, automatica: true };
const buscar = { name: "Buscar actualizaciones" };
const reiniciar = { name: "Reiniciar para actualizar" };
const HORA = 3600000;

async function turno(page, horas) {
  await page.waitForFunction((ms) => [...window.turnos.values()].some((turno) => turno.ms === ms), horas * HORA);
  await page.evaluate(() => {
    const [id, turno] = [...window.turnos][0];
    window.turnos.delete(id);
    turno.fn();
  });
}
try {
  const copia = "0123456789abcdef0123456789abcdef";
  const pendientes = [copia];
  await escenario({}, async (page) => {
    await page.getByText("Quedó una copia de recuperación", { exact: false }).waitFor();
    assert.equal(await page.evaluate(() => S.file), "D:/datos/pedido.binam");
    await page.evaluate(() => { GDX.dirty.on = true; });
    await page.getByRole("button", { name: "Recuperar", exact: true }).click();
    await page.locator("#close-cancel").click();
    assert.equal(await page.evaluate(() => S.file), "D:/datos/pedido.binam");
  }, { project: "D:/datos/pedido.binam", recuperacion: { pendientes } });
  await escenario({}, async (page) => {
    await page.getByText("Quedó una copia de recuperación", { exact: false }).waitFor();
    assert.equal(await page.evaluate(() => S.file), "D:/datos/pedido.pbix");
  }, { startup: "D:/datos/pedido.pbix", recuperacion: { pendientes } });
  await escenario({}, async (page) => {
    await page.waitForFunction(() => S.file === "D:/datos/recuperado.binam");
    const descartada = page.waitForResponse("**/api/version/descartar");
    await page.evaluate(() => requestNativeClose(() => {}));
    assert.deepEqual((await descartada).request().postDataJSON(), { id: copia });
  }, { recuperacion: { id: copia, pendientes } });
  await escenario({}, async (page) => {
    await page.waitForFunction(() => copiaRecuperada !== null);
    let repetidas = 0;
    page.on("request", (peticion) => { if (peticion.url().endsWith("/api/version/recuperar")) repetidas++; });
    await page.reload();
    await page.waitForFunction(() => !!S.model);
    await page.waitForTimeout(500);
    assert.equal(repetidas, 0);
    assert.equal(await page.getByText("Quedó una copia de recuperación", { exact: false }).count(), 0);
    assert.equal(await page.evaluate(() => copiaRecuperada), copia);
  }, { recuperacion: { id: copia, pendientes } });
  await escenario({}, async (page) => {
    await page.waitForFunction(() => S.file === "D:/datos/recuperado.binam" && copiaRecuperada === null);
  }, { coincide: true, recuperacion: { id: copia, pendientes } });
  await escenario({ permiso: null }, async (page, busquedas, guardado) => {
    await page.locator("#permiso-version").waitFor();
    assert.equal(busquedas(), 0);
    await page.getByRole("button", { name: "No buscar" }).click();
    await page.locator("#permiso-version").waitFor({ state: "detached" });
    assert.equal(guardado(), false);
    assert.equal(busquedas(), 0);
  });
  await escenario({ permiso: false, modo: "desactivadas" }, async (page, busquedas, guardado) => {
    const dialogos = [];
    page.on("dialog", async (dialogo) => {
      dialogos.push(dialogo.message());
      await dialogo.dismiss();
    });
    await page.evaluate(() => ACT.options("Actualizaciones"));
    const opciones = page.getByRole("dialog", { name: "Opciones" });
    const selector = opciones.getByRole("combobox", { name: "Modo de actualización" });
    const permiso = page.locator("#permiso-version");
    await selector.selectOption("avisar");
    await permiso.waitFor();
    await page.keyboard.press("Escape");
    await permiso.waitFor({ state: "detached" });
    assert.equal(await opciones.count(), 1, "Escape solo cierra la solicitud de permiso");
    assert.equal(await selector.inputValue(), "desactivadas");
    assert.equal(guardado(), undefined);
    assert.equal(busquedas(), 0);
    for (const nombre of ["No buscar", "Cerrar"]) {
      await selector.selectOption("avisar");
      await permiso.getByRole("button", { name: nombre, exact: true }).click();
      await permiso.waitFor({ state: "detached" });
      assert.equal(await selector.inputValue(), "desactivadas");
      assert.equal(guardado(), undefined);
      assert.equal(busquedas(), 0);
    }
    await selector.selectOption("avisar");
    const buscada = page.waitForResponse("**/api/version/buscar");
    await permiso.getByRole("button", { name: "Permitir búsqueda" }).click();
    await buscada;
    await permiso.waitFor({ state: "detached" });
    assert.equal(await selector.inputValue(), "avisar");
    assert.equal(guardado(), true);
    assert.equal(busquedas(), 1);
    assert.deepEqual(dialogos, []);
  });
  await escenario({ ...activa }, async (page) => {
    const aviso = page.locator("#aviso-version");
    await aviso.getByRole("button", { name: "Actualizar" }).waitFor();
    assert.equal(await page.locator(".mdl-modal").count(), 0);
    assert.equal(await aviso.locator("img").count(), 0);
    assert.equal(await aviso.getByRole("link", { name: "Notas de la versión" }).getAttribute("href"),
      "https://github.com/BenjaminSVG/BINAM-DATA/releases/tag/v0.1.1");
    await aviso.getByRole("button", { name: "Cerrar aviso de actualización" }).click();
    await aviso.waitFor({ state: "detached" });
    await page.reload();
    await page.evaluate(() => ACT.options("Actualizaciones"));
    await page.getByRole("button", buscar).waitFor();
    assert.equal(await aviso.count(), 0);
    await page.getByRole("button", buscar).click();
    await aviso.getByRole("button", { name: "Actualizar" }).waitFor();
  });
  await escenario({ ...activa, automatica: false }, async (page) => {
    const aviso = page.locator("#aviso-version");
    await aviso.getByRole("link", { name: "Descarga manual" }).waitFor();
    assert.equal(await aviso.getByRole("button", reiniciar).count(), 0);
  });
  await escenario({ permiso: true, sinRed: true }, async (page, busquedas) => {
    await page.evaluate(() => ACT.options("Actualizaciones"));
    await page.getByText("La red está desactivada.").waitFor();
    assert.equal(busquedas(), 0);
    assert.ok(await page.getByRole("button", buscar).isDisabled());
  });
  await escenario({ permiso: true, modo: "avisar", errorBusqueda: "La firma de la actualización no es válida." }, async (page) => {
    await page.evaluate(() => ACT.options("Actualizaciones"));
    await page.getByRole("button", buscar).click();
    await page.getByText("La firma de la actualización no es válida.").waitFor();
    assert.equal(await page.getByRole("button", reiniciar).count(), 0);
  });
  const intermitente = { ...activa, errorBusqueda: "No se pudo buscar una versión nueva." };
  await escenario(intermitente, async (page, busquedas) => {
    for (const [indice, horas] of [1, 2, 4, 6, 6].entries()) {
      assert.equal(await page.locator("#aviso-version").count(), 0);
      await page.waitForFunction((ms) => [...window.turnos.values()].some((turno) => turno.ms === ms), horas * HORA);
      assert.equal(busquedas(), indice + 1);
      await turno(page, horas);
    }
    await page.waitForFunction(() => [...window.turnos.values()].some(({ ms }) => ms === 6 * 3600000));
    delete intermitente.errorBusqueda;
    await turno(page, 6);
    await page.locator("#aviso-version").waitFor();
    await turno(page, 24);
    await turno(page, 24);
  });
  const desactivada = { ...activa, modo: "desactivadas" };
  await escenario(desactivada, async (page, busquedas) => {
    await page.evaluate(() => ACT.options("Actualizaciones"));
    const modo = page.getByRole("combobox", { name: "Modo de actualización" });
    assert.equal(await modo.inputValue(), "desactivadas");
    assert.equal(busquedas(), 0);
    assert.ok(await page.getByRole("button", buscar).isDisabled());
    await modo.selectOption("avisar");
    await page.locator("#aviso-version").waitFor({ state: "attached" });
    assert.equal(busquedas(), 1);
    await page.reload();
    await page.locator("#aviso-version").waitFor();
    assert.equal(busquedas(), 2);
  });
  for (const modo of ["avisar", "automaticas"]) {
    const descarga = { ...activa, modo };
    await escenario(descarga, async (page, _busquedas, _permiso, llamadas) => {
      const aviso = page.locator("#aviso-version");
      if (modo === "avisar") {
        await aviso.getByRole("button", { name: "Actualizar" }).waitFor();
        assert.deepEqual(llamadas(), { descargas: 0, instalaciones: 0 });
        await aviso.getByRole("button", { name: "Actualizar" }).click();
      }
      await aviso.getByText("37 %").waitFor();
      assert.deepEqual(llamadas(), { descargas: 1, instalaciones: 0 });
      if (modo === "avisar") {
        descarga.error = "No se pudo descargar el instalador.";
        descarga.fase = "error";
        await aviso.getByRole("button", { name: "Reintentar" }).click();
        await aviso.getByText("37 %").waitFor();
      }
      descarga.fase = "listo";
      await aviso.getByRole("button", reiniciar).waitFor();
      await aviso.getByText("Tu trabajo no se perderá: se guarda una copia y se recupera al volver.").waitFor();
      assert.equal(llamadas().instalaciones, 0);
      await aviso.getByRole("button", reiniciar).click();
      await page.waitForFunction(() => window.cierre === "closeConfirmed");
      assert.equal(llamadas().instalaciones, 1);
    });
  }
} finally {
  await browser.close();
}
