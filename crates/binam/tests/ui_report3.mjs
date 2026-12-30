// Informe parte A (notes/33-informe-medido.md): tamaño de página por página, fondo del lienzo, papel tapiz, panel Tema y JSON del tema.
// node ui_report3.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
void out;
process.on("unhandledRejection", (e) => { if (!/TargetClosedError/.test(String(e))) { console.log("FAIL rechazo no controlado: " + e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", e.stack); });
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const ev = (f, a) => p.evaluate(f, a);
const savedReport = async () => { await wait(900); return (await (await p.request.get(url + "/api/project")).json()).report; };
await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(700);
const tab = async (t) => { await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300); };
const dims = () => ev(() => ({ W: PAGE_W, H: PAGE_MIN_H, C: COLS, cw: $("#canvas").style.width, ch: $("#canvas").style.height, bw: $("#pagebox").style.width }));
const fmtTab = async () => { await ev(() => { S.sel = null; S.vtab = "format"; renderCanvas(); renderViz(); }); await wait(200); };
const openSec = async (n) => { const h = p.locator('#vizpane .fhead', { hasText: n }).first(); if ((await h.getAttribute("aria-expanded")) !== "true") await h.click(); await wait(200); };
const sel = async (fmt, v) => { await p.selectOption(`[data-fmt="${fmt}"]`, String(v)); await wait(350); };
const num = async (fmt, v) => { await p.fill(`[data-fmt="${fmt}"]`, String(v)); await p.locator(`[data-fmt="${fmt}"]`).dispatchEvent("change"); await wait(350); };

/* ---- 1. compatibilidad: página sin dato = 1280x720, Medio ---- */
let d = await dims();
check(d.W === 1280 && d.H === 720 && d.C === 20 && d.cw === "1280px", "página sin tamaño guardado: 1280x720 (20 columnas de 64 px)");
check(await ev(() => PGF.size(page()).va === "mid"), "Alineación vertical por defecto: Medio");

/* ---- 2. secciones de Formato de página ---- */
await fmtTab();
const heads = await p.locator("#vizpane .fmt > .fsec2 .ft").allInnerTexts();
check(["Información de la página", "Configuración del lienzo", "Fondo del lienzo", "Papel tapiz", "Panel de filtros", "Tarjetas de filtro"].every((n, i) => heads[i] === n), "Formato de página: las 6 secciones medidas en orden: " + heads.join(" | "));
check((await p.locator('#vizpane .fhead[title="Área debajo de los objetos visuales"]').count()) === 1 && (await p.locator('#vizpane .fhead[title="Área detrás del lienzo"]').count()) === 1, "tooltips medidos de Fondo del lienzo y Papel tapiz");

/* ---- 3. Configuración del lienzo ---- */
await openSec("Configuración del lienzo");
check(JSON.stringify(await p.locator('[data-fmt="page.size.type"] option').allInnerTexts()) === JSON.stringify(["16:9", "4:3", "Carta", "Información sobre herramientas", "Personalizado"]), "Tipo: 16:9, 4:3, Carta, Información sobre herramientas, Personalizado");
check(JSON.stringify(await p.locator('[data-fmt="page.size.size"] option').allInnerTexts()) === JSON.stringify(["1280x720 (HD)", "1920x1080 (Full HD)", "2560x1440 (QHD)", "3840x2160 (4K UHD)"]), "16:9: 1280x720, 1920x1080, 2560x1440, 3840x2160");
await sel("page.size.type", "4:3");
d = await dims();
// Texto visible actualizado por el cambio de marca.
check(d.W === 960 && d.H === 720 && d.C === 15 && d.cw === "960px", "4:3 toma 960x720 (Estándar) y el lienzo mide 960 px (15 columnas)");
// Texto visible actualizado por el cambio de marca.
check(JSON.stringify(await p.locator('[data-fmt="page.size.size"] option').allInnerTexts()) === JSON.stringify(["800x600 (SVGA)", "960x720 (Estándar)", "1024x768 (XGA)", "1440x1080 (HD)", "1600x1200 (UXGA)", "2048x1536 (QXGA)"]), "4:3: los 6 tamaños medidos");
await sel("page.size.size", "2048x1536");
check((await dims()).W === 2048, "Tamaño 2048x1536 aplicado");
await sel("page.size.type", "letter");
d = await dims(); check(d.W === 816 && d.H === 1056, "Carta: 816x1056");
await sel("page.size.type", "tooltip");
d = await dims(); check(d.W === 400 && d.H === 300, "Información sobre herramientas: 400x300 por defecto");
check(JSON.stringify(await p.locator('[data-fmt="page.size.size"] option').allInnerTexts()) === JSON.stringify(["320x240 (objeto visual único)", "400x300 (varios objetos visuales)", "600x450 (mini informe)"]), "Información sobre herramientas: 320x240, 400x300, 600x450");
await sel("page.size.type", "16:9");
d = await dims(); check(d.W === 1920 && d.H === 1080, "16:9: 1920x1080 por defecto");
await sel("page.size.type", "custom");
check((await p.locator('[data-fmt="page.size.w"]').inputValue()) === "1920" && (await p.locator('[data-fmt="page.size.h"]').inputValue()) === "1080", "Personalizado parte del tamaño anterior");
await num("page.size.w", 1); check((await dims()).W === 100, "un ancho de 1 se corrige a 100");
await num("page.size.w", 99999); check((await dims()).W === 9999, "99999 queda en 9999");
await num("page.size.w", 1000); await num("page.size.h", 500);
d = await dims(); check(d.W === 1000 && d.H === 500 && Math.abs(d.C - 15.625) < 1e-9, "Personalizado 1000x500 (columnas fraccionarias)");
check(await ev(() => PGF.size(page()).type === "custom"), "tipo Personalizado");

/* ---- 4. alineación vertical ---- */
await ev(() => setZoom(40)); await wait(300);
check((await ev(() => parseFloat($("#pagebox").style.marginTop))) > 20, "Medio: la página se centra en vertical");
await sel("page.size.va", "top");
check((await ev(() => parseFloat($("#pagebox").style.marginTop))) === 0 && await ev(() => $("#canvaswrap").classList.contains("va-top")), "Superior: la página queda arriba");
await sel("page.size.va", "mid");
await ev(() => fitZoom());

/* ---- 5. cuadrícula, zoom y arrastre usan el tamaño de la página ---- */
await sel("page.size.type", "16:9"); await sel("page.size.size", "1280x720");
await ev(() => { S.grid = false; ACT.grid(); }); await wait(200);
check(await ev(() => $("#canvas").classList.contains("grid")), "cuadrícula activa");
await ev(() => ACT.grid()); await wait(100);
const fitOk = await ev(() => { fitZoom(); const z = S.zEff, w = $("#canvaswrap"); return z * PAGE_W <= w.clientWidth && z * pageHeight() <= w.clientHeight + 1; });
check(fitOk, "Ajustar a la ventana respeta el tamaño dinámico");
await ev(() => { page().visuals.forEach((v) => { v.x = 0; v.y = 0; }); });
await sel("page.size.type", "tooltip"); await sel("page.size.size", "320x240");
check(await ev(() => { const v = page().visuals[0]; const cw = PAGE_W / COLS; return cw === 64 && COLS === 5; }), "con 320 px hay 5 columnas de 64 px");
await sel("page.size.type", "16:9"); await sel("page.size.size", "1280x720");

/* ---- 6. página nueva: 1920x1080 por página ---- */
await ev(() => addPage()); await wait(600);
const NP = await ev(() => S.page);
d = await dims();
check(d.W === 1920 && d.H === 1080 && d.cw === "1920px", "página nueva 1920x1080 (Full HD)");
check(await ev(() => S.report.pages[0].size.w === 1280 && S.report.pages[S.page].size.w === 1920), "el tamaño es por página");
await ev(() => { S.page = 0; renderAll(); }); await wait(300);
check((await dims()).W === 1280, "volver a la primera página restaura 1280");
await ev((n) => { S.page = n; renderAll(); }, NP); await wait(300);
await fmtTab(); await openSec("Configuración del lienzo");
await sel("page.size.type", "4:3"); await sel("page.size.size", "1024x768");
await ev(() => { S.page = 0; renderAll(); }); await wait(200);

/* ---- 7. persistencia + PBIR (page.pbi.width/height) ---- */
const rep = await savedReport();
check(rep.pages[NP].size.w === 1024 && rep.pages[NP].size.h === 768 && rep.pages[NP].pbi.width === 1024 && rep.pages[NP].pbi.height === 768, "page.size y page.pbi.width/height guardados en el proyecto");
check(rep.pages[0].size.w === 1280, "la primera página conserva 1280");

/* ---- 8. exportación respeta el tamaño por página ---- */
const png = await ev(async () => (await OBX.pagePng(null, 1)).map((x) => [x.w, x.h]));
check(png.length === NP + 1 && png[0][0] === 1280 && png[NP][0] === 1024 && png[NP][1] === 768, "PNG: cada página con su tamaño " + JSON.stringify(png));
const pdf = await ev(async () => { await M5.pdf({ noPrint: true }); const r = { css: document.getElementById("pgstyle").textContent, w: [...document.getElementById("printroot").children].map((e) => e.style.width) }; M5.endPdf(); return r; });
check(/@page pg0\{size:1280px 720px/.test(pdf.css) && new RegExp("@page pg" + NP + "\{size:1024px 768px").test(pdf.css) && pdf.w[NP] === "1024px", "PDF: @page con el tamaño de cada página");
const sld = await ev(() => { const z = OBX.pptx([{ png: new Uint8Array([1]), w: 960, h: 720, notes: "" }]); let s = ""; for (let i = 0; i < z.length; i++) s += String.fromCharCode(z[i]); return (/<p:sldSz cx="(\d+)" cy="(\d+)"/.exec(s) || []).slice(1).map(Number); });
check(sld.length === 2 && sld[0] === 12192000 && sld[1] === 9144000, "PPTX: la diapositiva sigue la proporción de la primera página (4:3) " + JSON.stringify(sld));

/* ---- 9. Fondo del lienzo ---- */
await fmtTab(); await openSec("Fondo del lienzo");
check((await p.locator('[data-fmt="page.bg.fit"]').isDisabled()), "Ajuste de imagen desactivado hasta cargar una imagen");
await p.locator('[data-fmt="page.bg.color"]').fill("#336699"); await p.locator('[data-fmt="page.bg.color"]').dispatchEvent("change"); await wait(300);
// E2: Desktop 2.160 mide la transparencia por defecto del Fondo del lienzo en 14 %, de modo que el primer cambio de color se guarda con transp 14 (color-mix al 86 %); el color sigue siendo #336699.
check(/#336699|51, ?102, ?153/i.test(await ev(() => $("#canvas").style.backgroundColor)) && (await ev(() => page().bg.color)) === "#336699" && (await ev(() => page().bg.transp)) === 14, "Fondo del lienzo: color aplicado (con la transparencia por defecto de 14 % medida)");
await num("page.bg.transp", 50);
check(/color-mix/.test(await ev(() => $("#canvas").style.backgroundColor)) || /rgba/.test(await ev(() => $("#canvas").style.backgroundColor)), "Transparencia 50 % aplicada");
const png1 = path.join(os.tmpdir(), "ui_report3_bg.png");
fs.writeFileSync(png1, Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGP8z8DwnwEMGBgAIDMD/HQxwh4AAAAASUVORK5CYII=", "base64"));
let [fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 5000 }), p.click('[data-fmt="page.bg.img"]')]);
await fc.setFiles(png1); await wait(700);
check(await ev(() => !!page().bg.img && !!$("#canvas > .pgbg") && /url\("data:image\/png/.test($("#canvas > .pgbg").style.backgroundImage)), "Imagen cargada como fondo del lienzo (hijo .pgbg)");
check(!(await p.locator('[data-fmt="page.bg.fit"]').isDisabled()), "Ajuste de imagen se activa con imagen");
check(JSON.stringify(await p.locator('[data-fmt="page.bg.fit"] option').allInnerTexts()) === JSON.stringify(["Ajustar", "Ampliar", "Rellenar"]), "Ajuste: Ajustar, Ampliar, Rellenar");
const big = path.join(os.tmpdir(), "ui_report3_big.png");
fs.writeFileSync(big, Buffer.alloc(4 * 1024 * 1024 + 10, 1));
await ev(() => { page().bg.img = null; });
[fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 5000 }), p.click('[data-fmt="page.bg.img"]')]);
await fc.setFiles(big); await wait(900);
check(await ev(() => !page().bg.img) && /4 MB/.test(await ev(() => document.querySelector(".toast, #toast")?.textContent || "")), "una imagen de más de 4 MB se rechaza");
const rep2 = await savedReport();
check(rep2.pages[0].bg.color === "#336699" && rep2.pages[0].bg.transp === 50, "fondo persistido en el proyecto");
await ev(() => { page().bg = { color: "#ffffff", transp: 0 }; saveReport(); renderCanvas(); });

/* ---- 10. Papel tapiz ---- */
await fmtTab(); await openSec("Papel tapiz");
await p.locator('[data-fmt="page.wp.color"]').fill("#aa5500"); await p.locator('[data-fmt="page.wp.color"]').dispatchEvent("change"); await wait(300);
check((await ev(() => $("#canvaswrap").style.backgroundColor)).replace(/\s/g, "") === "rgb(170,85,0)", "Papel tapiz: color aplicado a #canvaswrap (detrás del lienzo)");
[fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 5000 }), p.click('[data-fmt="page.wp.img"]')]);
await fc.setFiles(png1); await wait(700);
check(await ev(() => /data:image\/png/.test($("#canvaswrap").style.backgroundImage) && $("#canvaswrap").style.backgroundSize === "100% 100%"), "Papel tapiz con imagen: «Ajustar» estira sobre toda el área");
await num("page.wp.transp", 40);
check(await ev(() => /linear-gradient/.test($("#canvaswrap").style.backgroundImage)), "Transparencia del papel tapiz");
await p.click('[data-fmt="page.wp.clear"]'); await wait(300);
check(await ev(() => !page().wp.img && $("#canvaswrap").style.backgroundImage === ""), "Quitar imagen");
await ev(() => { page().wp = {}; saveReport(); renderCanvas(); });

/* ---- 11. botones de la cinta Diseño ---- */
await tab("Diseño");
for (const [lab, sec] of [["Tamaño de la página", "Configuración del lienzo"], ["Fondo del lienzo", "Fondo del lienzo"], ["Papel tapiz", "Papel tapiz"]]) {
  await ev(() => { S.fopen.clear(); S.vtab = "build"; renderViz(); });
  await p.click(`#ribbon .rbtn[aria-label="${lab}"]`); await wait(400);
  check((await p.locator(`#vizpane .fhead[aria-expanded="true"]`, { hasText: sec }).count()) === 1 && (await ev(() => S.vtab)) === "format", `cinta Diseño > ${lab} abre ${sec}`);
}

/* ---- 12. panel Tema ---- */
await p.click('#ribbon .rbtn[aria-label="Personalización del tema"]'); await wait(400);
check((await ev(() => S.vtab)) === "theme" && (await p.locator('#vizpane .vlabel').innerText()) === "Tema", "Personalización del tema abre el panel Tema");
check(JSON.stringify(await p.locator("#vizpane [data-themepane] > .fsec2 .ft").allInnerTexts()) === JSON.stringify(["Configuración del tema", "Colores", "Texto", "Propiedades visuales", "Página", "Panel de filtros", "Tarjetas de filtro"]), "las 7 secciones medidas del panel Tema");
await openSec("Configuración del tema");
check((await p.locator('[data-fmt="theme.name"]').count()) === 1 && (await p.locator('[data-fmt="theme.base"]').count()) === 1 && (await p.locator('[data-fmt="theme.saveBase"]').count()) === 1, "Configuración: nombre, tema base y «Guardar selección de tema base…»");
check(!(await p.locator('[data-fmt="theme.saveBase"]').isChecked()), "«Guardar selección…» desactivado por defecto");
await openSec("Colores");
const nc = await p.locator('#vizpane [data-fmt^="theme.color"]').count();
check(nc >= 5, "Colores de datos: Color 1..N con selector (" + nc + ")");
await p.locator('[data-fmt="theme.color1"]').fill("#123456"); await p.locator('[data-fmt="theme.color1"]').dispatchEvent("change"); await wait(400);
check(await ev(() => S.report.themeCustom.all[0] === "#123456" && S.report.themeCustom.c[0] === "#123456"), "cambiar Color 1 crea el tema personalizado");
check(/Colores estructurales: no medido/.test(await p.locator("#vizpane").innerText()), "lo no medido queda marcado «no medido»");
await openSec("Texto"); await p.locator('[data-fmt="theme.textFont"]').fill("Georgia"); await p.locator('[data-fmt="theme.textFont"]').dispatchEvent("change"); await wait(300);
check(await ev(() => $("#canvas").style.fontFamily.includes("Georgia")), "Texto > General > Fuente se aplica al lienzo");
await openSec("Página"); await num("theme.pageW", 1200); await num("theme.pageH", 900);
await ev(() => addPage()); await wait(500);
check((await dims()).W === 1200 && (await dims()).H === 900, "Tema > Página > Ancho/Alto define las páginas nuevas");
await ev(() => { deletePage(); }); await wait(300);

/* ---- 13. JSON del tema: exportación e ida y vuelta ---- */
await ev(() => { window.__sf = null; window.saveFile = async (n, m, t) => { window.__sf = [n, t]; return true; }; });
await p.click('[data-fmt="theme.download"]'); await wait(300);
let j = await ev(() => JSON.parse(window.__sf[1])); const fn = await ev(() => window.__sf[0]);
check(fn === "Tema.json" && Object.keys(j).join() === "name,dataColors" && j.dataColors[0] === "#123456", "Descargar tema: Tema.json con name y dataColors");
const tj = path.join(os.tmpdir(), "ui_report3_tema.json");
const cols = Array.from({ length: 32 }, (_, i) => "#" + (0x100000 + i * 0x010101).toString(16).padStart(6, "0"));
// El tema medido en Desktop usa cadenas de color en minimum y maximum (notes/40, §3; ui_theme.mjs).
const importedTheme = { name: "Fidex", dataColors: cols, visualStyles: { "card": { "*": { background: [{ color: { solid: { color: "#fff" } } }] } }, "*": { "*": { x: [1] } } }, icons: { a: 1 }, minimum: "#000000", maximum: "#ffffff", foreground: "#111111" };
fs.writeFileSync(tj, JSON.stringify(importedTheme));
[fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 5000 }), p.click('[data-fmt="theme.import"]')]);
await fc.setFiles(tj); await wait(500);
check(await ev(() => S.report.themeCustom.n === "Fidex" && S.report.themeCustom.all.length === 32), "Importar tema: nombre y 32 colores de datos");
await p.click('[data-fmt="theme.download"]'); await wait(300);
j = await ev(() => JSON.parse(window.__sf[1]));
check(JSON.stringify(j) === JSON.stringify(importedTheme), "Descargar tema: name, dataColors, visualStyles, icons, minimum, maximum y foreground se conservan literalmente");
check(await ev(() => { const c = themeColors(); return c && c.length === 32; }), "los colores importados alimentan los visuales");
const rep3 = await savedReport();
check(rep3.themeCustom.json.visualStyles.card && rep3.themeCustom.n === "Fidex", "tema persistido en el proyecto");
await openSec("Colores"); await p.click('[data-fmt="theme.reset"]'); await wait(300);
check(await ev(() => !S.report.themeCustom), "Restablecer al tema base");

check(errors.length === 0, "sin errores de consola: " + errors.slice(0, 3).join(" | "));
console.log(`\n${pass} passed, ${fail} failed`);
await b.close();
