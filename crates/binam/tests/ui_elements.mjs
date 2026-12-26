// Insertar > Formas e Imagen y Ver > Vista de página (menú): node ui_elements.mjs <url> <outdir>. Medido en Desktop 2.159 (notes/23-medicion-final.md).
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
process.on("unhandledRejection", (e) => { if (!/TargetClosedError|has been closed/.test(String(e && (e.name + e.message)))) { console.error(e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 600) => p.waitForTimeout(ms);

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(500);
const nvis = () => p.evaluate(() => page().visuals.length);
const n0 = await nvis();

/* Insertar > Formas: 3 secciones (6 + 12 + 6) medidas en Desktop */
await p.click('#menutabs [data-tab="Insertar"]');
await p.click('.rbtn[data-act="shapes"]'); await settle(300);
const secs = await p.locator(".shapes-menu h4").allInnerTexts();
check(secs.join("|") === "Rectángulos|Formas básicas|Flechas de bloque" && await p.locator(".shapes-menu button[data-shape]").count() === 24, "Formas: galería con 3 secciones y 24 formas");
check((await p.locator(".shp-sec").evaluateAll((e) => e.map((x) => x.querySelectorAll("button").length))).join() === "6,12,6", "Formas: 6 rectángulos, 12 básicas, 6 flechas");
await p.click('.shapes-menu [data-shape="heart"]'); await settle(500);
const sv = await p.evaluate(() => { const v = page().visuals.at(-1); return { type: v.type, shape: v.shape }; });
check(await nvis() === n0 + 1 && sv.type === "shape" && sv.shape === "heart", "insertar una forma crea el visual con la forma elegida");
check(await p.locator('#canvas .visual[data-id] svg[aria-label="Corazón"]').count() === 1, "la forma se dibuja como SVG");

/* Insertar > Imagen: marcador gris, ajuste «Ajustar» por defecto */
await p.click('#menutabs [data-tab="Insertar"]');
await p.click('.rbtn[data-act="image"]'); await settle(500);
const iv = await p.evaluate(() => page().visuals.at(-1).type);
check(iv === "image" && (await p.locator(".img-ph p").innerText()) === "Seleccionar imagen en el panel de formato en Estilo", "Imagen: marcador con el texto medido");
check(await p.locator('.img-ctl select option[selected], .img-ctl select').first().inputValue() === "contain", "Imagen: ajuste por defecto «Ajustar»");
await p.locator(".img-ctl select").selectOption("cover"); await settle(400);
check(await p.evaluate(() => page().visuals.at(-1).fit) === "cover", "Imagen: el ajuste se guarda");
await p.evaluate(() => { const v = page().visuals.at(-1); v.src = "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw=="; saveReport(); redrawVisual(v); }); await settle(500);
check(await p.locator('#canvas img[style*="object-fit:cover"]').count() === 1, "Imagen: con archivo se dibuja con object-fit");
await settle(600);
const saved = await p.evaluate(async () => (await (await fetch("/api/report")).json()).pages.flatMap((pg) => pg.visuals).filter((v) => v.type === "shape" || v.type === "image").map((v) => v.type + ":" + (v.shape || v.fit)));
check(saved.join() === "shape:heart,image:cover", "persisten en el informe: " + saved.join());

/* Ver > Vista de página: menú de 3 opciones */
await p.click('#menutabs [data-tab="Ver"]');
await p.click('.rbtn[data-act="fit"]'); await settle(300);
check((await p.locator(".mdl-menu button").allInnerTexts()).join("|") === "Ajustar a la página|Ajustar al ancho|Tamaño real", "Vista de página: Ajustar a la página / Ajustar al ancho / Tamaño real");
await p.locator(".mdl-menu button", { hasText: "Tamaño real" }).click(); await settle(300);
check(await p.evaluate(() => S.z) === 1, "«Tamaño real» pone el zoom al 100 %");
await p.click('.rbtn[data-act="fit"]'); await p.locator(".mdl-menu button", { hasText: "Ajustar al ancho" }).click(); await settle(300);
check(await p.evaluate(() => S.z > 0 && S.z <= 2 && Math.abs(S.z * PAGE_W - ($("#canvaswrap").clientWidth - 32)) < 80), "«Ajustar al ancho» ajusta el ancho de la página");
await p.click('.rbtn[data-act="fit"]'); await p.locator(".mdl-menu button", { hasText: "Ajustar a la página" }).click(); await settle(300);
check(await p.evaluate(() => S.z === null), "«Ajustar a la página» vuelve al ajuste automático");
check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 2).join(" | "));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
