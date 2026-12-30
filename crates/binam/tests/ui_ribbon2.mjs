// Cinta Insertar/Ver: objetos visuales de IA insertan su visual, Bloquear objetos bloquea y persiste: node ui_ribbon2.mjs <url> [outdir]
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n, contentType: n.endsWith(".js") ? "text/javascript" : "text/css" }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 400) => p.waitForTimeout(ms);
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(600);
await p.click('#menutabs [data-tab="Insertar"]');

/* ---- Objetos visuales de IA ---- */
for (const [label, type] of [["Elementos influyentes clave", "keyinf"], ["Esquema jerárquico", "decomp"], ["Narrativa", "smart"]]) {
  const n0 = await p.evaluate(() => page().visuals.length);
  await p.click(`#ribbon .rbtn[aria-label="${label}"]`); await settle(400);
  const r = await p.evaluate(() => ({ n: page().visuals.length, t: page().visuals.at(-1).type, modal: document.querySelectorAll(".mdl-modal").length }));
  check(r.n === n0 + 1 && r.t === type && r.modal === 0, `Insertar > ${label} añade un visual ${type} sin aviso de stub`);
}

/* ---- Bloquear objetos ---- */
await p.click('#menutabs [data-tab="Ver"]');
const lk = '#ribbon .rbtn[aria-label="Bloquear objetos"]';
check(!(await p.evaluate(() => page().visuals.some((v) => v.locked))), "al inicio ningún objeto está bloqueado");
await p.click(lk); await settle(300);
check(await p.evaluate(() => page().visuals.every((v) => v.locked) && page().lockObjects === true), "Bloquear objetos bloquea todos los visuales de la página");
check(await p.locator(lk + " .cbx.on").count() === 1, "la casilla queda marcada");
check(await p.locator(".visual.locked").count() === await p.locator(".visual").count(), "el lienzo marca los visuales como bloqueados");
// persiste en el proyecto guardado
const saved = await p.evaluate(async () => { const j = await (await fetch("/api/project")).json(); const pg = j.report.pages[S.page]; return pg.lockObjects === true && pg.visuals.every((v) => v.locked); });
check(saved, "el bloqueo se guarda en el proyecto (GET /api/project)");
// arrastrar un visual bloqueado no lo mueve
const before = await p.evaluate(() => { const v = page().visuals[0]; return [v.x, v.y]; });
const bx = await p.locator(".visual .vh").first().boundingBox();
await p.mouse.move(bx.x + 20, bx.y + 5); await p.mouse.down(); await p.mouse.move(bx.x + 220, bx.y + 150, { steps: 6 }); await p.mouse.up(); await settle(300);
check(JSON.stringify(before) === JSON.stringify(await p.evaluate(() => { const v = page().visuals[0]; return [v.x, v.y]; })), "un visual bloqueado no se arrastra");
await p.click(lk); await settle(300);
check(await p.evaluate(() => !page().visuals.some((v) => v.locked) && !page().lockObjects), "segundo clic desbloquea");
check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
