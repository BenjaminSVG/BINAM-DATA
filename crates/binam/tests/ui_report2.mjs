// Informe (auditoria notes/31): Editar interacciones y Texto alternativo en la cinta, colores del tema en los visuales,
// orden del visual que se guarda, Actualizar marcador.   node ui_report2.mjs <url> <outdir>
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
void out;
process.on("unhandledRejection", (e) => { if (!/TargetClosedError/.test(String(e))) { console.log("FAIL rechazo no controlado: " + e); process.exitCode = 1; } }); // Playwright rechaza al cerrar la pagina tras waitForEvent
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
const wait = (ms = 500) => p.waitForTimeout(ms);
const ev = (f, a) => p.evaluate(f, a);
const fresh = async () => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(700);
};
const savedReport = async () => { await wait(800); return (await (await p.request.get(url + "/api/project")).json()).report; };
const selV = async (id) => { await ev((id) => { S.sel = id; S.multi = new Set([id]); renderCanvas(); renderViz(); }, id); await wait(500); };
const tab = async (t) => { await p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click(); await wait(300); };
const barFills = () => ev(() => [...document.querySelectorAll('.visual[data-id="v6"] svg rect')].map((e) => e.getAttribute("fill")).filter((x) => x && x !== "none" && x !== "transparent" && !/^rgba?\(/.test(x)));

await fresh();

/* ---- 1. Formato > Editar interacciones ya no es un stub ---- */
await selV("v6"); await tab("Formato");
check((await p.locator('#ribbon [data-act="editint"]').count()) === 1 && (await p.locator('#ribbon [data-act="na:Editar interacciones"]').count()) === 0, "Formato > Editar interacciones tiene acción propia (no es un stub)");
await p.click('#ribbon [data-act="editint"]'); await wait(500);
check(await ev(() => document.body.classList.contains("editint")), "al pulsarlo se activa el modo de edición de interacciones");
check((await p.locator(".visual .vint .vi2").count()) >= 3, "los demás visuales muestran Filtrar / Resaltar / Ninguno");
check((await p.locator("#ribbon .mdl-modal, .mdl-modal").count()) === 0, "sin diálogo de «función local no implementada»");
await p.locator('.visual[data-id="v7"] .vint .vi2[data-m="none"]').click(); await wait(400);
let rep = await savedReport();
const v6 = rep.pages[0].visuals.find((v) => v.id === "v6");
check(v6.interactions && v6.interactions.to && v6.interactions.to.v7 === "none", "la interacción v6→v7 «Ninguno» se guarda en el informe: " + JSON.stringify(v6.interactions));
await ev(() => ACT.editint()); await wait(300);

/* ---- 2. Formato > Texto alternativo abre el campo ---- */
await selV("v6"); await tab("Formato");
check((await p.locator('#ribbon [data-act="alttext"]').count()) === 1, "Formato > Texto alternativo tiene acción propia");
await p.click('#ribbon [data-act="alttext"]'); await wait(600);
const altIn = p.locator('#pane-viz [data-fmt^="alt"]').first();
check((await altIn.count()) === 1 && (await altIn.isVisible()), "se abre Formato > General > Texto alternativo con el campo visible");
await altIn.fill("Ventas por categoría"); await altIn.dispatchEvent("change"); await wait(600);
check((await ev(() => document.querySelector('.visual[data-id="v6"]').getAttribute("aria-label"))) === "Ventas por categoría", "el texto alternativo llega al aria-label del visual");
rep = await savedReport();
check(rep.pages[0].visuals.find((v) => v.id === "v6").format.alt.text === "Ventas por categoría", "el texto alternativo se guarda");

/* ---- 3. Colores de datos del tema en los visuales ---- */
await fresh();
const f0 = await barFills();
check(f0.length > 0 && f0.every((c) => c === "#2f80ed"), "tema Predeterminado: barra con el azul propio #2f80ed (" + f0 + ")");
await tab("Diseño");
await p.click('#ribbon .thm[data-i="5"]'); await wait(800); // Pastel: #e0527f primero
const f5 = await barFills();
check(f5.length > 0 && f5.every((c) => c === "#e0527f"), "tema Pastel: la barra usa el primer color de datos del tema #e0527f (" + f5 + ")");
const ln = await ev(() => [...document.querySelectorAll('.visual[data-id="v7"] svg polyline')].map((e) => e.getAttribute("stroke")).filter((x) => x && x !== "none"));
check(ln.includes("#e0527f"), "la línea también (" + ln.slice(0, 2) + ")");
// paleta elegida expresamente en el visual: no la pisa el tema
await ev(() => { const v = visual("v6"); v.format.colors = { ...(v.format.colors || {}), palette: "fria" }; saveReport(); renderCanvas(); }); await wait(700);
const ff = await barFills();
check(ff.length > 0 && ff.every((c) => c === "#2563eb"), "paleta «Fría» del visual no se ve afectada por el tema (" + ff + ")");
await ev(() => { delete visual("v6").format.colors; saveReport(); renderCanvas(); });
// importar un tema de 8 colores: se usan los 8 y se descargan los 8
const tf = path.join(os.tmpdir(), "ui_report2_tema.json");
fs.writeFileSync(tf, JSON.stringify({ name: "Ocho", dataColors: ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#00ffff", "#ff00ff", "#888888", "#123456"], background: "#ffffff" }));
const [fc] = await Promise.all([p.waitForEvent("filechooser", { timeout: 5000 }), p.click('#ribbon [data-act="themeload"]')]);
await fc.setFiles(tf); await wait(900);
const f8 = await barFills();
check(f8.length > 0 && f8.every((c) => c === "#ff0000"), "tema importado: primer color #ff0000 en la barra (" + f8 + ")");
check((await ev(() => S.report.themeCustom.all.length)) === 8, "themeCustom guarda los 8 colores de dataColors");
await ev(() => { visual("v6").fields.series = []; visual("v6").format.colors = { vary: true }; saveReport(); renderCanvas(); }); await wait(800);
const fv = await barFills();
check(fv.length >= 3 && fv[2] === "#0000ff", "color por categoría: la 3ª barra usa el 3er color del tema importado (" + fv + ")");
const [dl] = await Promise.all([p.waitForEvent("download", { timeout: 5000 }), p.click('#ribbon [data-act="themesave"]')]);
const js = JSON.parse(fs.readFileSync(await dl.path(), "utf8"));
check(Array.isArray(js.dataColors) && js.dataColors.length === 8 && js.dataColors[7] === "#123456" && js.name === "Ocho", "Descargar tema conserva los 8 colores y el nombre: " + JSON.stringify(js).slice(0, 120));
rep = await savedReport();
check(rep.themeCustom && rep.themeCustom.all && rep.themeCustom.all.length === 8, "el tema importado persiste con sus 8 colores");
await p.goto(url); await p.waitForSelector(".visual .card-val"); await wait(900);
const fr = await barFills();
check(fr.length > 0 && fr[0] === "#ff0000", "tras recargar el informe, los colores del tema siguen aplicados (" + fr.slice(0, 3) + ")");

/* ---- 4. El orden elegido en un visual se guarda ---- */
await fresh();
const labels = () => ev(() => [...document.querySelectorAll('.visual[data-id="v6"] svg text')].map((t) => t.textContent).filter((t) => /^[A-Za-z]/.test(t) && !["Ventas", "Categoria"].includes(t))); // sin los títulos de eje (R129)
const l0 = await labels();
await p.locator('.visual[data-id="v6"]').hover(); await wait(300);
await p.locator('.visual[data-id="v6"] [aria-label="Más opciones"]').first().click(); await wait(300);
await p.locator(".ix-menu button", { hasText: /^Ordenar por/ }).first().click(); await wait(300);
await p.locator(".ix-menu button", { hasText: /^Categoria/ }).first().click(); await wait(800);
await p.locator('.visual[data-id="v6"]').hover(); await p.locator('.visual[data-id="v6"] [aria-label="Más opciones"]').first().click(); await wait(300);
await p.locator(".ix-menu button", { hasText: /^Ordenar por/ }).first().click(); await wait(300);
await p.locator(".ix-menu button", { hasText: /^Orden ascendente/ }).first().click(); await wait(800);
const l1 = await labels();
check(JSON.stringify(l1) === JSON.stringify([...l1].sort()) && JSON.stringify(l0) !== JSON.stringify(l1), "Ordenar por categoría A→Z reordena: " + l0 + " → " + l1);
rep = await savedReport();
check(JSON.stringify(rep.pages[0].visuals.find((v) => v.id === "v6").sort) === JSON.stringify({ col: 0, desc: false }), "el orden se guarda en el informe (visual.sort)");
check(!JSON.stringify(rep).includes('"_o"'), "las claves internas siguen sin guardarse");
await p.goto(url); await p.waitForSelector(".visual .card-val"); await wait(1200);
const l2 = await labels();
check(JSON.stringify(l2) === JSON.stringify(l1), "tras recargar, el visual conserva el orden: " + l2);

/* ---- 5. Marcadores: Actualizar ---- */
await fresh(); await tab("Ver");
await p.click('#ribbon [data-act="pane2:bm"]'); await wait(400);
check((await p.locator("#pane-bm.off").count()) === 0, "panel Marcadores abierto");
await p.click("#bm-add"); await wait(300);
await p.click("#bmbody .bm-item .bm-more"); await wait(200);
check((await p.locator("#bm-menu .bm-upd").count()) === 1, "el menú de cada marcador tiene Actualizar");
await p.keyboard.press("Escape"); await p.mouse.click(5, 5); await wait(100);
await ev(() => { visual("v5").hidden = true; saveReport(); renderCanvas(); M5.panes(); }); await wait(400);
await p.click("#bmbody .bm-item .bm-more"); await p.click("#bm-menu .bm-upd"); await wait(500);
await ev(() => { visual("v5").hidden = false; saveReport(); renderCanvas(); }); await wait(300);
await p.click("#bmbody .bm-item .bm-name"); await wait(700);
check(await ev(() => !!visual("v5").hidden), "tras Actualizar, aplicar el marcador restaura el estado nuevo (v5 oculto)");
rep = await savedReport();
check(rep.bookmarks.length === 1 && rep.bookmarks[0].name === "Marcador 1" && rep.bookmarks[0].state.hidden.v5 === true, "el marcador actualizado conserva su nombre y el estado nuevo en el informe");

check(errors.length === 0, "0 errores de consola" + (errors.length ? ": " + errors.join(" | ") : ""));
console.log(`\n${pass} ok, ${fail} fallos`);
await wait(800); await ctx.close().catch(() => {}); await b.close();
