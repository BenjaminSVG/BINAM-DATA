import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8787";
// un navegador por proveedor: con uno solo, Edge se cierra al abrir el segundo contexto
for (const provider of [["arcgis", "ArcGIS", "arcgis"], ["azure", "Azure Maps", "azuremap"]]) {
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  try {
    await verifyProvider(browser, ...provider);
  } finally {
    await browser.close();
  }
}
console.log("2 passed, 0 failed");

async function verifyProvider(browser, provider, name, visualType) {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await context.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const external = [], requests = [];
  const attribution = name + " · <b>Datos simulados</b>";
  const printCredit = " · Microsoft product screen shot(s) reprinted with permission from Microsoft Corporation.";
  const displayedAttribution = attribution + (provider === "azure" ? printCredit : "");
  let state = "sin_clave", keyBody, responseMode = "ok", png;
  await context.route("**/*", (route) => {
    const address = new URL(route.request().url());
    if (address.origin === new URL(url).origin || address.protocol === "data:" || address.protocol === "blob:") return route.continue();
    external.push(address.href);
    return route.abort();
  });
  await context.route("**/api/maps/settings", (route) => route.fulfill({ json: {
    provider, allow_network: state !== "sin_red", has_key: state !== "sin_clave", state,
  } }));
  await context.route("**/api/maps/key/" + provider, (route) => {
    keyBody = route.request().postData();
    state = "sin_aprobar";
    return route.fulfill({ json: { has_key: true, state } });
  });
  await context.route("**/api/maps/origin", (route) => {
    assert.deepEqual(route.request().postDataJSON(), { confirmed: true, provider });
    state = "ok";
    return route.fulfill({ json: { has_key: true, state } });
  });
  await context.route("**/api/maps/tiles", (route) => {
    const request = route.request().postDataJSON();
    assert.equal(request.provider, provider);
    requests.push(request);
    if (responseMode === "ocupado") {
      responseMode = "ok";
      return route.fulfill({ json: { state: "ocupado" } });
    }
    if (["clave_rechazada", "cuota", "fallo"].includes(responseMode)) {
      return route.fulfill({ json: { state: responseMode } });
    }
    const tiles = request.tiles.map(() => png);
    if (responseMode === "missing") tiles[0] = null;
    return route.fulfill({ json: { state: "ok", tiles, attribution: responseMode === "no_credit" ? "" : responseMode === "zenrin" ? "© Zenrin" : attribution } });
  });

  const page = await context.newPage();
  await page.goto(url);
  await page.click('#menutabs [data-tab="Archivo"]');
  await page.click('[data-act="sample"]');
  await page.locator("#toast").filter({ hasText: "Proyecto de ejemplo cargado" }).waitFor(); // la carga sustituye el informe
  await page.waitForSelector(".visual .card-val");
  png = await page.evaluate(() => {
    const image = document.createElement("canvas");
    image.width = image.height = 512;
    const painter = image.getContext("2d");
    painter.fillStyle = "#ff00f1";
    painter.fillRect(0, 0, 512, 512);
    return image.toDataURL("image/png");
  });
  const visualId = await page.evaluate((visualType) => {
    addPage();
    const map = addVisual(visualType);
    map.fields.groups = [{ table: "Clientes", column: "Ciudad" }];
    Object.assign(map, { x: 0, y: 0, w: 14, h: 11 });
    map.format.mapctl = { zoom: true };
    renderCanvas();
    return map.id;
  }, visualType);
  const map = page.locator(`#canvas [data-id="${visualId}"] .mapbox`);
  await map.locator("circle.mk").first().waitFor();
  await LiveState("sin_red");
  await map.locator("path.land").first().waitFor({ state: "attached" });
  assert.equal(requests.length, 0);

  await LiveState("sin_clave");
  await page.evaluate(() => ACT.options("Seguridad"));
  await page.getByText(provider === "azure" ? /60\.000 teselas al mes/ : /1\.500\.000 teselas al mes/).waitFor();
  assert.equal(await page.locator("#maps-provider").inputValue(), provider);
  await page.locator("#" + provider + "-key").fill("clave-simulada");
  await page.getByRole("button", { name: "Guardar clave" }).click();
  await page.getByText("Clave de " + name + " guardada.").waitFor();
  assert.equal(keyBody, "clave-simulada");
  assert.equal(await page.locator("#" + provider + "-key").inputValue(), "");
  await page.keyboard.press("Escape");
  await map.getByRole("button", { name: "Conectar mapa" }).click();
  await page.locator("#network-confirm").getByRole("button", { name: "Confirmar" }).click();
  await map.locator(".maptiles image").first().waitFor();
  assert.equal(await map.locator("path.land, .mname, .region").count(), 0);
  assert.ok(await map.locator("circle.mk").count() > 0);
  assert.equal(await map.locator(".mapattr").innerText(), displayedAttribution);
  assert.equal(await map.locator(".mapattr b").count(), 0);
  assert.equal(await map.locator(".mapattr").evaluate((element) => getComputedStyle(element).fontSize), "12px");
  assert.deepEqual(Object.keys(requests[0]).sort(), ["provider", "style", "tiles", "z"]);

  for (const mode of ["missing", "no_credit"]) {
    responseMode = mode;
    const request = page.waitForResponse("**/api/maps/tiles");
    await map.locator('[data-mz="in"]').click();
    await request;
    await map.locator("path.land").first().waitFor();
    assert.equal(await map.locator(".maptiles image").count(), 0);
    assert.match(await map.locator(".mapattr").innerText(), /Natural Earth/);
  }
  responseMode = "ok";
  await map.locator('[data-mz="home"]').click();
  await map.locator(".maptiles image").first().waitFor();
  responseMode = "ocupado";
  const beforeRetry = requests.length;
  await map.locator('[data-mz="in"]').click();
  await map.locator(".maptiles image").first().waitFor();
  assert.equal(requests.length, beforeRetry + 2);

  for (const [mode, message] of [
    ["clave_rechazada", name + " rechazó la clave."],
    ["cuota", "Se alcanzó el límite mensual de teselas."],
  ]) {
    responseMode = mode;
    await map.locator('[data-mz="out"]').click();
    await map.locator(".mapattr").filter({ hasText: message }).waitFor();
    const beforeRedraw = requests.length;
    await map.locator('[data-mz="in"]').click();
    await map.locator(".mapattr").filter({ hasText: message }).waitFor();
    assert.equal(requests.length, beforeRedraw);
    responseMode = "ok";
    await page.evaluate(async () => { await LiveMaps.refresh(true); renderCanvas(); });
    await map.locator(".maptiles image").first().waitFor();
  }

  const rendered = await page.evaluate(async (id) => {
    await M5.pdf({ noPrint: true });
    const printMap = document.querySelector("#printroot .maptiles");
    const printAttribution = printMap?.closest(".mapbox").querySelector(".mapattr").textContent;
    M5.endPdf();
    const { bytes } = await OBX.visualPng(page().visuals.find((visual) => visual.id === id));
    const image = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    const painter = canvas.getContext("2d");
    painter.drawImage(image, 0, 0);
    const pixels = painter.getImageData(0, 0, canvas.width, canvas.height).data;
    const includesTiles = pixels.some((value, index) => index % 4 === 0 &&
      value === 255 && pixels[index + 1] === 0 && pixels[index + 2] === 241);
    return { printAttribution, includesTiles };
  }, visualId);
  assert.deepEqual(rendered, { printAttribution: displayedAttribution, includesTiles: true });
  const download = page.waitForEvent("download");
  await page.evaluate(() => OBX.exportPdf());
  assert.match((await download).suggestedFilename(), /\.pdf$/);

  if (provider === "azure") {
    responseMode = "zenrin";
    await map.locator('[data-mz="out"]').click();
    await map.locator(".mapattr").filter({ hasText: "Zenrin" }).waitFor();
    await page.evaluate(() => M5.pdf({ noPrint: true }));
    assert.equal(await page.locator("#printroot .maptiles").count(), 0);
    assert.ok(await page.locator("#printroot .mapbox path.land").count() > 0);
    await page.evaluate(() => M5.endPdf());
  }

  const geometry = await page.evaluate(() => [256, 512].map((size) => {
    const atDateLine = tilesFor({ left: -size * 2 + 1, top: 0, span: size * 2 }, [2, 1], size);
    const pole = tilesFor({ left: 0, top: -size * 2, span: size * 2 }, [1, 1], size);
    const known = tilesFor({ left: 0, top: 0, span: size * 2 }, [size * 2, size * 2], size);
    return [atDateLine.tiles, pole, known.positions[3]];
  }));
  assert.deepEqual(geometry, [256, 512].map((size) => [[[1, 0], [0, 0]], null, { index: 3, x: size, y: size, size }]));
  assert.deepEqual(external, []);
  await context.close();

  async function LiveState(next) {
    state = next;
    await page.evaluate(async () => { await LiveMaps.refresh(); renderCanvas(); });
  }
}
