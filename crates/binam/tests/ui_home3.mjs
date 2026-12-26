// Inicio (3): Copiar formato (un solo uso), desplazamiento de Pegar, tamaños de Nuevo objeto visual y Cuadro de texto.  node ui_home3.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8805";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const st = (a) => p.evaluate((a) => { const e = document.querySelector(`#ribbon .rbtn[data-act="${a}"]`); return e ? (e.getAttribute("aria-disabled") === "true" ? "off" : "on") : "none"; }, a);
const pressed = () => p.evaluate(() => document.querySelector('#ribbon .rbtn[data-act="cpfmt"]').getAttribute("aria-pressed") === "true");
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(800);
await p.click('#menutabs [data-tab="Inicio"]');

/* ---- tamaños de nacimiento: 300x300 en (100,100) de 1280x720 ---- */
const px = (id) => p.evaluate((id) => { const v = visual(id), cw = PAGE_W / COLS; return [v.x * cw, v.y * ROW_H, v.w * cw, v.h * ROW_H]; }, id);
await p.click('#ribbon .rbtn[data-act="newvisual"]'); await wait(400);
let nid = await p.evaluate(() => S.sel);
check(JSON.stringify((await px(nid)).map(Math.round)) === "[100,100,300,300]", "Nuevo objeto visual: 300x300 en (100,100) px del lienzo");
await p.click('#ribbon .rbtn[data-act="textbox"]'); await wait(500);
nid = await p.evaluate(() => S.sel);
check(JSON.stringify((await px(nid)).map(Math.round)) === "[100,100,300,300]", "Cuadro de texto: 300x300 en (100,100) px del lienzo");
check(await p.evaluate((id) => !visual(id).html, nid), "el cuadro de texto nace vacío");
await p.mouse.click(5, 500); await wait(300);

/* ---- Copiar formato ---- */
await p.evaluate(() => { IX.select([]); deselect(); }); await wait(200);
check((await st("cpfmt")) === "off", "sin selección: Copiar formato desactivado");
const [A, B2] = await p.evaluate(() => { const a = addVisual("column"), b = addVisual("bar"); b.x = a.x + a.w; b.y = a.y; saveReport(); renderCanvas(); return [a.id, b.id]; });
await p.evaluate(([a]) => { const v = visual(a); v.format.colors = { palette: "warm" }; v.format.labels = { show: true, position: "outside" }; v.format.title = { text: "Origen" }; saveReport(); renderCanvas(); IX.select([a]); }, [A]); await wait(400);
check((await st("cpfmt")) === "on", "visual seleccionado: Copiar formato activado");
const tip = await p.locator('#ribbon .rbtn[data-act="cpfmt"]').getAttribute("title");
check(/¿Le gusta el formato/.test(tip) && /Seleccione el elemento/.test(tip), "tooltip de Copiar formato medido");
await p.click('#ribbon .rbtn[data-act="cpfmt"]'); await wait(300);
check(await pressed(), "queda activado (aria-pressed)");
check(await p.evaluate(() => document.body.classList.contains("ix-brush") && getComputedStyle(document.querySelector("#canvas .visual")).cursor.includes("url(")), "cursor de pincel durante el modo");
const rest = (id) => p.evaluate((b) => JSON.stringify([visual(b).fields, visual(b).x, visual(b).y, visual(b).w, visual(b).h, visual(b).format.title]), id);
const before = await rest(B2);
await p.locator(`#canvas .visual[data-id="${B2}"]`).click({ position: { x: 30, y: 30 } }); await wait(400);
const f = await p.evaluate((b) => visual(b).format, B2);
check(f.colors && f.colors.palette === "warm" && f.labels && f.labels.position === "outside" && f.labels.show === true, "columnas -> barras: copia colores y etiquetas de datos");
check((await rest(B2)) === before, "no copia campos, posición, tamaño ni el texto del título");
check(!(await pressed()), "el modo termina tras aplicar (un solo uso)");
check(await p.evaluate(() => !document.body.classList.contains("ix-brush")), "el cursor vuelve a normal");
await p.evaluate((b) => { visual(b).format.labels = { show: false }; }, B2);
await p.locator(`#canvas .visual[data-id="${A}"]`).click({ position: { x: 30, y: 30 } }); await wait(300);
check(await p.evaluate((b) => visual(b).format.labels.show === false, B2), "un segundo clic ya no aplica nada");
// Esc cancela
await p.evaluate((a) => IX.select([a]), A); await wait(200);
await p.click('#ribbon .rbtn[data-act="cpfmt"]'); await wait(200);
await p.keyboard.press("Escape"); await wait(200);
check(!(await pressed()) && (await p.evaluate(() => !document.body.classList.contains("ix-brush"))), "Esc cancela el modo");
await p.locator(`#canvas .visual[data-id="${B2}"]`).click({ position: { x: 30, y: 30 } }); await wait(300);
check(await p.evaluate((b) => visual(b).format.labels.show === false, B2), "tras Esc el siguiente clic solo selecciona");
// tipos distintos: solo propiedades comunes
const T2 = await p.evaluate(() => addVisual("card").id); await wait(200);
await p.evaluate((a) => IX.select([a]), A); await wait(200);
await p.click('#ribbon .rbtn[data-act="cpfmt"]'); await wait(200);
await p.locator(`#canvas .visual[data-id="${T2}"]`).click({ position: { x: 20, y: 20 } }); await wait(400);
check(await p.evaluate((t) => { const f = visual(t).format; return !f.xAxis && !f.yAxis && !f.grid; }, T2), "tipos distintos: no copia propiedades que el destino no tiene (ejes)");
check(!(await pressed()), "tipos distintos: el modo también termina");
await p.evaluate(([a, b]) => IX.select([a, b]), [A, B2]); await wait(200);
check((await st("cpfmt")) === "off", "con varios visuales seleccionados: Copiar formato desactivado");

/* ---- Pegar: copia desplazada ---- */
await p.evaluate((a) => IX.select([a]), A); await wait(200);
const o = await px(A);
await p.click('#ribbon .rbtn[data-act="copy"]'); await p.click('#ribbon .rbtn[data-act="paste"]'); await wait(400);
const pid = await p.evaluate(() => S.sel || [...S.multi][0]);
const pc = await px(pid);
check(pid !== A && Math.abs(pc[0] - o[0] - 8) < 0.01 && Math.abs(pc[1] - o[1] - 8) < 0.01 && Math.abs(pc[2] - o[2]) < 0.01, "Pegar: copia seleccionada y desplazada +8,+8 px del lienzo");
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 120) : ""));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
