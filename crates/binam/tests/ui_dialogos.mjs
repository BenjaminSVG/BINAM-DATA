// Ventanas propias de confirmar y pedir texto, en lugar de las del navegador. node ui_dialogos.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1400, height: 900 } });
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const errors = []; let native = 0;
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => { native++; d.dismiss(); });
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); if (!ok) process.exitCode = 1; };
await p.goto(url); await p.waitForSelector(".pg-add");
const pages = () => p.evaluate(() => S.report.pages.length);
// la ventana se abre y se cierra un instante después de la tecla o el clic
const cerrada = () => p.waitForSelector(".bd-dlg", { state: "detached" });
const ask = async () => { await p.hover(".pg.on"); await p.click(".pg.on .pg-del"); await p.waitForSelector(".bd-dlg[open]"); };
await p.click(".pg-add"); const n = await pages();
await ask(); await p.keyboard.press("Escape"); await cerrada(); check(await pages() === n, "Escape no elimina la página");
await ask(); await p.keyboard.press("Delete"); await p.keyboard.press("Enter"); await cerrada(); check(await pages() === n, "Intro en un borrado cancela (el foco está en Cancelar)");
await ask(); await p.click(".bd-dlg .bd-no"); await cerrada(); check(await pages() === n, "Cancelar no elimina");
await ask(); await p.click(".bd-dlg .bd-si"); await cerrada(); check(await pages() === n - 1, "Eliminar borra la página");
const pedir = () => p.evaluate(() => { window.r = undefined; DLG.prompt("Nombre", "Uno").then((v) => { window.r = v; }); }).then(() => p.waitForSelector(".bd-dlg[open] input:focus"));
await pedir(); await p.keyboard.type("Dos"); await p.keyboard.press("Enter"); await cerrada(); check(await p.evaluate(() => window.r) === "Dos", "pedir texto: Intro lo devuelve");
await pedir(); await p.keyboard.press("Escape"); await cerrada(); check(await p.evaluate(() => window.r) === null, "pedir texto: Escape devuelve null");
const visualId = await p.evaluate(() => {
  const v = addVisual("card");
  S.sel = v.id;
  DLG.confirm("¿Eliminar?", { danger: true });
  return v.id;
});
await p.waitForSelector(".bd-dlg[open]");
await p.keyboard.press("Delete");
check(await p.evaluate((id) => !!visual(id), visualId), "Supr dentro del diálogo conserva el visual seleccionado");
await p.keyboard.press("Control+k");
check(await p.locator("#palette").count() === 0, "Ctrl+K dentro del diálogo no abre la paleta");
await p.keyboard.press("Escape"); await cerrada();
check(await p.locator(".bd-dlg").count() === 0 && native === 0 && errors.length === 0, "sin restos, sin ventanas del navegador ni errores " + errors.join(" | "));
await b.close();
