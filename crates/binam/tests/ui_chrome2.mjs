// Cinta simplificada, barra de título, panel Datos agrupado por tabla y página activa (notes/53 filas 8, 9, 1): node ui_chrome2.mjs <url> <outdir>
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
if (process.env.DEV_WEB) await ctx.route(/\/[a-z0-9]+\.(js|css)$/, (r) => { const n = new URL(r.request().url()).pathname.slice(1); return fs.existsSync(process.env.DEV_WEB + "/" + n) ? r.fulfill({ path: process.env.DEV_WEB + "/" + n }) : r.continue(); });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
// acciones de todos los botones de la cinta, estén en ella o en el menú «…»
const acts = () => p.evaluate(() => [...document.querySelectorAll("#ribbon .rbtn:not(.rmore-btn), .rmore-pop .rbtn")].map((x) => x.dataset.act).sort().join("|"));

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
const prev = await p.waitForFunction(() => S.report);
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForFunction((r) => S.report !== r, prev); await settle();
await p.click('#menutabs [data-tab="Inicio"]');

// 1. cinta clásica por defecto; la simplificada conserva todos los botones
check(!(await p.evaluate(() => document.querySelector("#ribbon").classList.contains("compact"))), "la cinta clásica sigue siendo la predeterminada");
const classic = await acts(), classicH = await p.evaluate(() => document.querySelector("#ribbon").offsetHeight);
await p.evaluate(() => { OPT.ribbonCompact = true; saveOpt(); applyOpt(); }); await settle(300);
check(await p.evaluate(() => document.querySelector("#ribbon").classList.contains("compact")), "con la opción, la cinta pasa a modo simplificado");
const h1 = await p.evaluate(() => document.querySelector("#ribbon").offsetHeight);
check(h1 < classicH && h1 <= 60, `cinta de una sola línea (${h1}px frente a ${classicH}px)`);
check(await p.evaluate(() => [...document.querySelectorAll("#ribbon .rg-name")].every((e) => getComputedStyle(e).display === "none")), "sin rótulos de grupo");
check(await p.evaluate(() => new Set([...document.querySelectorAll("#ribbon .rgroup .rbtn")].map((x) => Math.round(x.getBoundingClientRect().top / 4))).size <= 2), "los botones están en una sola fila");
check((await acts()) === classic, "todos los botones siguen existiendo (en la cinta o en «…»)");
await p.screenshot({ path: out + "/chrome2_compact_1600.png", clip: { x: 0, y: 0, width: 1600, height: 140 } });

// 2. ventana estrecha: lo que no cabe va al menú «…» y sigue funcionando
await p.setViewportSize({ width: 900, height: 700 }); await settle(600);
check((await p.locator(".rmore-btn").count()) === 1, "ventana estrecha: aparece el botón «…»");
check(await p.evaluate(() => { const t = document.querySelector("#ribbon .rtab"); return t.scrollWidth <= t.clientWidth + 1; }), "la cinta no se desborda");
check((await acts()) === classic, "ningún botón se pierde al desbordar");
await p.click(".rmore-btn"); await settle(200);
check(await p.locator(".rmore-pop").isVisible(), "el menú «…» se abre");
const popActs = await p.evaluate(() => [...document.querySelectorAll(".rmore-pop .rbtn")].map((x) => x.dataset.act));
check(popActs.length > 0, "el menú «…» lista " + popActs.length + " botones");
const act = popActs.includes("copilot") ? "copilot" : popActs.includes("publish") ? "publish" : null;
if (act) {
  await p.evaluate((n) => { window.__hit = 0; ACT[n] = () => { window.__hit++; }; }, act); // se sustituye la acción: lo que se comprueba es que el botón movido sigue enlazado
  await p.locator(`.rmore-pop .rbtn[data-act="${act}"]`).click(); await settle(200);
  check((await p.evaluate(() => window.__hit)) === 1, "un botón del menú «…» ejecuta su acción (" + act + ")");
}
await p.setViewportSize({ width: 1600, height: 1000 }); await settle(600);
check((await p.locator(".rmore-pop").count()) === 0 || !(await p.locator(".rmore-pop").first().isVisible()), "al ensanchar, el menú «…» se vacía");
await p.evaluate(() => { OPT.ribbonCompact = false; saveOpt(); applyOpt(); }); await settle(300);
check(!(await p.evaluate(() => document.querySelector("#ribbon").classList.contains("compact"))) && (await acts()) === classic, "volver a la cinta clásica restaura los mismos botones");

// 3. barra de título
await p.evaluate(() => { document.querySelector("#savedat").textContent = "Guardado por última vez: 15:58"; }); await settle(150);
const sv = await p.locator("#savedat").innerText();
check(/^Guardado por última vez: Hoy a las \d{1,2}:\d{2}\s[ap]\.\s?m\.$/.test(sv), "título: «" + sv + "»");
check((await p.locator('.titlebar [data-act="save"], .titlebar #btn-undo, .titlebar #btn-redo, .titlebar [data-act="options"], .titlebar #btn-signin, .titlebar .avatar').count()) === 6, "título: guardar, deshacer, rehacer, ajustes, iniciar sesión y avatar");

// 4. panel Datos: las medidas dentro de su tabla
const grp = await p.evaluate(() => {
  const homes = new Map(S.model.measures.map((m) => [m.name, m.home]));
  const head = (t) => t.querySelector(":scope > .thead").textContent.trim();
  const bad = [...document.querySelectorAll("#fieldtree .field.measure")].filter((f) => { const hm = homes.get(f.querySelector(".fname").textContent); return hm && head(f.closest(".tbl")) !== hm; }).length;
  return { n: document.querySelectorAll("#fieldtree .field.measure").length, bad,
    aside: [...document.querySelectorAll("#fieldtree > .tbl")].filter((t) => head(t) === "Medidas" && !S.model.tables.some((x) => x.name === "Medidas")).length,
    mixed: [...document.querySelectorAll("#fieldtree > .tbl")].filter((t) => t.querySelector(".field.measure") && t.querySelector(".field:not(.measure)")).length };
});
check(grp.n > 0 && grp.bad === 0, `panel Datos: ${grp.n} medidas, cada una dentro de la tabla de su casa (${grp.bad} fuera de sitio)`);
check(grp.aside === 0, "panel Datos: ya no hay un grupo «Medidas» aparte");
check(grp.mixed >= 1, "panel Datos: la tabla muestra columnas y medidas juntas");
await p.screenshot({ path: out + "/chrome2_datos.png", clip: { x: 1300, y: 150, width: 300, height: 500 } });

// 5. página activa guardada
await p.evaluate(() => { while (S.report.pages.length < 2) addPage(); saveReport(); }); await settle(900);
await ctx.route("**/api/report", async (r) => { if (r.request().method() !== "GET") return r.continue(); const res = await r.fetch(); const j = await res.json(); j.activePage = j.pages[1].id ?? j.pages[1].name; return r.fulfill({ response: res, json: j }); });
await p.reload(); await p.waitForFunction(() => S.report && S.page === 1, null, { timeout: 8000 }).catch(() => {});
check((await p.evaluate(() => S.page)) === 1, "el informe se abre en la página activa que entrega el servidor (report.activePage)");
await ctx.unroute("**/api/report");

check(errors.length === 0, "sin errores de consola " + errors.slice(0, 3).join(" | "));
console.log(`passed ${pass}, failed ${fail}`);
await p.close().catch(() => {}); await b.close().catch(() => {});
