import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { crc32, deflateRawSync } from "node:zlib";
import { join } from "node:path";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import assert from "node:assert/strict";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const origin = new URL(process.argv[2] || "http://127.0.0.1:8795").origin;
const shots = process.env.BINAM_TEST_OUT;
const browser = await chromium.launch({ channel: "msedge", headless: true });

function zip(entries) {
  const parts = [], directory = [];
  let offset = 0;
  for (const [name, value] of entries) {
    const filename = Buffer.from(name), bytes = Buffer.from(value), compressed = deflateRawSync(bytes);
    const local = Buffer.alloc(30), central = Buffer.alloc(46);
    local.writeUInt32LE(0x04034b50);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(8, 8);
    local.writeUInt32LE(crc32(bytes), 14);
    local.writeUInt32LE(compressed.length, 18);
    local.writeUInt32LE(bytes.length, 22);
    local.writeUInt16LE(filename.length, 26);
    central.writeUInt32LE(0x02014b50);
    local.copy(central, 6, 4, 30);
    central.writeUInt32LE(offset, 42);
    parts.push(local, filename, compressed);
    directory.push(central, filename);
    offset += local.length + filename.length + compressed.length;
  }
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(Buffer.concat(directory).length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, ...directory, end]);
}

const visual = { guid: "BinamDataPruebaBarras", displayName: "Barras de prueba", version: "1.0.0" };
const file = "resources/BinamDataPruebaBarras.pbiviz.json";
const outbound = [];
const peer = createServer((q, response) => { outbound.push(q.method + " " + q.url); response.end("Prueba"); }).listen(0, "127.0.0.1");
await new Promise((resolve) => peer.once("listening", resolve));
const target = "http://127.0.0.1:" + peer.address().port;
const capabilities = {
  dataRoles: [
    { name: "Category", kind: "Grouping", displayName: "Categoría" },
    { name: "Amount", kind: "Measure", displayName: "Importe" },
  ],
  objects: { bars: { displayName: "Barras", properties: { fill: { displayName: "Relleno", type: { fill: { solid: { color: true } } } } } } },
  dataViewMappings: [{ categorical: { categories: { for: { in: "Category" } }, values: { select: [{ bind: { to: "Amount" } }] } } }],
};
const probe = `
const fixtureUpdate = Bars.prototype.update;
Bars.prototype.update = function (options) {
  fixtureUpdate.call(this, options);
  const root = this.element, target = ${JSON.stringify(target)};
  const attempt = (name, fn) => { try { fn(); root.dataset[name] = "permitido"; } catch { root.dataset[name] = "bloqueado"; } };
  attempt("fetch", () => fetch(target));
  attempt("xhr", () => new XMLHttpRequest());
  attempt("websocket", () => new WebSocket(target.replace(/^http/, "ws")));
  attempt("eventsource", () => new EventSource(target));
  attempt("beacon", () => navigator.sendBeacon(target));
  attempt("popup", () => window.open(target));
  attempt("parentdoc", () => parent.document.title);
  attempt("storage", () => localStorage.getItem("a"));
  attempt("cookies", () => document.cookie);
  attempt("webrtc", () => new RTCPeerConnection());
  attempt("topnav", () => { top.location.href = target; });
  attempt("parentnav", () => { parent.location.href = target; });
  import(target + "/module.js").then(() => { root.dataset.module = "permitido"; }, () => { root.dataset.module = "bloqueado"; });
  const child = document.createElement("iframe");
  child.src = target + "/iframe"; root.append(child);
  attempt("childrealm", () => child.contentWindow.RTCPeerConnection);
  child.remove();
  const form = document.createElement("form");
  form.action = target + "/form"; root.append(form); form.submit(); form.remove();
  const nav = document.createElement("button");
  nav.textContent = "Probar navegación del marco";
  nav.onclick = () => { location.href = target + "/navigation"; }; root.append(nav);
};
`;
const source = readFileSync(new URL("./fixtures/customvisual-bars.js", import.meta.url), "utf8");
const entries = [
  ["package.json", JSON.stringify({ visual, resources: [{ resourceId: "r0", file }], metadata: { pbivizjson: { resourceId: "r0" } } })],
  [file, JSON.stringify({ visual, capabilities, content: { js: source + probe } })],
];
const bytes = zip(entries);
const hash = createHash("sha256").update(bytes).digest("hex");
async function until(check) {
  const end = Date.now() + 12000;
  while (Date.now() < end) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error("Tiempo agotado al comprobar el estado.");
}
try {
  const page = await browser.newPage();
  const frameErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error" && message.location().url.startsWith(origin + "/cv/")) frameErrors.push(message.text());
  });
  await page.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const route = origin + "/api/customvisual/inspect";
  assert.equal((await page.request.post(route, { data: bytes })).status(), 401);
  const documentResponse = await page.goto(process.argv[2] || origin);
  const csp = (await documentResponse.allHeaders())["content-security-policy"];
  assert.match(csp, /(?:^|;\s*)frame-src 'self'(?:;|$)/);
  assert.match(csp, /(?:^|;\s*)script-src 'self'(?:;|$)/);
  await page.locator("#vizpane .vgrid").waitFor();
  const request = page.request;
  assert.equal((await request.post(route, { data: zip([...entries, ["resources/../otro.js", "1"]]) })).status(), 400);
  assert.equal((await request.post(route, { data: zip([...entries, entries[0]]) })).status(), 400);
  const bomb = zip([...entries, ["resources/grande.js", Buffer.alloc((64 << 20) + 1)]]);
  assert.equal((await request.post(route, { data: bomb })).status(), 400);
  console.log("PASS sesión, ruta de ascenso, duplicados y límite de descompresión");
  await page.evaluate(() => openMoreViz());
// Texto visible actualizado por el cambio de marca.
  const gallery = page.getByRole("dialog", { name: "Objetos visuales" });
  await gallery.getByRole("button", { name: "AppSource" }).click();
  await gallery.getByText("Activa la red en Opciones.", { exact: true }).waitFor();
  const choose = async () => {
    const chooser = page.waitForEvent("filechooser");
    await gallery.getByRole("button", { name: "Desde un archivo" }).click();
    await (await chooser).setFiles({ name: "barras.pbiviz", mimeType: "application/octet-stream", buffer: bytes });
  };
  await choose();
  const confirm = page.getByRole("dialog", { name: "Importar un objeto visual" });
  const cancel = confirm.getByRole("button", { name: "Cancelar" });
  await cancel.waitFor();
  assert.ok(await cancel.evaluate((button) => button === document.activeElement));
  if (shots) await confirm.screenshot({ path: join(shots, "ui_customvisual_confirm.png") });
  await cancel.click();
  assert.equal(await page.evaluate(() => S.report.meta?.customVisuals), undefined);
  await choose();
  await confirm.getByText("SHA-256 " + hash).waitFor();
  await confirm.getByRole("button", { name: "Importar", exact: true }).click();
  await gallery.getByRole("button", { name: "Cerrar" }).click();
  await page.getByRole("button", { name: visual.displayName }).click();
  await page.getByText("Objeto visual personalizado inactivo.", { exact: true }).waitFor();
  await page.locator('.well[data-well="cv_Category"]').waitFor();
  await page.locator('.well[data-well="cv_Amount"]').waitFor();
  await until(() => page.evaluate(async (id) => {
    const saved = await api("GET", "/api/report");
    return Boolean(saved.meta?.customVisuals?.[id] && saved.pages.some((p) => p.visuals.some((v) => v.customVisualHash === id)));
  }, hash));
  assert.equal(await page.locator(".visual iframe").count(), 0);
  console.log("PASS confirmar por SHA-256, Cancelar con foco, añadir y guardar sin ejecución");
  assert.equal((await request.post(origin + "/api/customvisual/prepare", { data: bytes })).status(), 403);
  assert.equal((await request.get(origin + "/cv/" + hash + "/frame.html")).status(), 404);
  await page.evaluate(() => {
    const v = visual(S.sel);
    const group = page().visuals.find((x) => x.fields?.groups?.length)?.fields.groups[0];
    v.fields.cv_Category = [group];
    v.fields.cv_Amount = [{ type: "measure", name: S.model.measures[0].name }];
    renderViz();
  });
  await page.locator("#vizpane").getByRole("tab", { name: "Formato", exact: true }).click();
  await page.locator('[data-sec="cv_object_bars"]').click();
  await page.locator('[data-fmt="cv_object_bars.fill"]').fill("#dc4500");
  await page.getByRole("tab", { name: "Compilar visual", exact: true }).click();
  await page.evaluate(() => ACT.options("Seguridad"));
  // El mismo ajuste ahora se anuncia como interruptor.
  const toggle = page.getByRole("switch", { name: "Permitir objetos visuales personalizados" });
  await toggle.waitFor();
  assert.equal(await toggle.isChecked(), false);
  await toggle.check();
  await page.locator("#op-ok").click();
  await page.getByRole("button", { name: "Habilitar este visual" }).click();
  const execute = page.getByRole("dialog", { name: "Ejecutar un objeto visual" });
  assert.ok(await execute.getByRole("button", { name: "Cancelar" }).evaluate((button) => button === document.activeElement));
  await execute.getByRole("button", { name: "Ejecutar", exact: true }).click();
  const rendered = page.locator('iframe[data-rendered="true"]');
  await rendered.waitFor();
  const frame = page.frameLocator('iframe[data-rendered="true"]');
  const svg = frame.locator('svg[data-eval="42"]');
  await svg.waitFor();
  const bar = svg.locator("rect").first();
  assert.equal(await bar.getAttribute("fill"), "#dc4500");
  assert.equal(await frame.locator("#visual").getAttribute("data-format"), "consultado");
  await bar.dispatchEvent("pointerenter");
  await page.getByRole("tooltip").waitFor();
  await bar.dispatchEvent("click");
  await until(() => page.evaluate(() => S.cross?.vid === S.sel));
  const root = frame.locator('#visual[data-module="bloqueado"]');
  await root.waitFor();
  for (const key of ["fetch", "xhr", "websocket", "eventsource", "beacon", "popup", "parentdoc", "storage",
    "cookies", "webrtc", "topnav", "parentnav", "childrealm"]) {
    assert.equal(await root.getAttribute("data-" + key), "bloqueado", key);
  }
  if (shots) await page.screenshot({ path: join(shots, "ui_customvisual.png") });
  await frame.getByRole("button", { name: "Probar navegación del marco" }).dispatchEvent("click");
  await page.waitForTimeout(500);
  assert.equal(outbound.length, 0, "Solicitudes HTTP del marco: " + outbound.join(", "));
  console.log("PASS ejecución en iframe, datos, formato, selección, tooltip, aislamiento y cero solicitudes HTTP");
  if (process.env.BINAM_REAL_PBIVIZ) {
    const real = readFileSync(process.env.BINAM_REAL_PBIVIZ);
    const meta = await (await request.post(route, { data: real })).json();
    assert.match(meta.guid, /^ClusterMap/);
    const resources = process.env.BINAM_REAL_CV_REPORT ? JSON.parse(readFileSync(process.env.BINAM_REAL_CV_REPORT, "utf8")) : null;
    const id = await page.evaluate(async ({ meta, base64, resources }) => {
      if (resources) {
        S.report.pbi = { ...S.report.pbi, customResources: resources };
        await api("PUT", "/api/report", S.report);
      } else {
        S.report.meta.customVisuals[meta.hash] = { ...meta, package: base64 };
      }
      const v = addVisual("custom:" + meta.guid, false, { hash: resources ? undefined : meta.hash, name: meta.name });
      const groups = page().visuals.flatMap((vis) => vis.fields?.groups || []).filter((f) => f.table && f.column);
      v.fields.cv_PersonaGroup = [groups[0]];
      v.fields.cv_ReferenceName = [groups.find((f) => f.table !== groups[0].table) || groups[0]];
      v.fields.cv_ReferenceCount = [{ type: "measure", name: S.model.measures[0].name }];
      renderViz();
      return v.id;
    }, { meta, base64: real.toString("base64"), resources });
    const item = page.locator(`.visual[data-id="${id}"]`);
    await item.getByRole("button", { name: "Habilitar este visual" }).click();
    await execute.getByRole("button", { name: "Ejecutar", exact: true }).click();
    try { await item.locator('iframe[data-rendered="true"]').waitFor({ timeout: 12000 }); }
    catch { throw new Error("ClusterMap: " + (await item.innerText()).replace(/\s+/g, " ")
      + " " + frameErrors.slice(-2).join(" ").replace(/\s+/g, " ").slice(0, 450)); }
    if (shots) await page.screenshot({ path: join(shots, "ui_customvisual_cluster.png") });
    console.log("PASS ejecución del paquete real " + meta.guid);
  }
} finally {
  await browser.close();
  peer.close();
}
