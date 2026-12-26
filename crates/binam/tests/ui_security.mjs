// Seguridad de la interfaz (notes/30-seguridad.md): un proyecto malicioso no puede ejecutar script al dibujar nombres de tablas, campos,
// medidas, paginas, titulos ni propiedades de formas/imagenes/cuadros de texto; y las paginas externas no llegan a la API.
// node ui_security.mjs <url> <outdir>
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
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const dialogs = [];
p.on("dialog", (d) => { dialogs.push(d.message()); d.dismiss().catch(() => {}); });

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await settle(300);

/* 1) proyecto malicioso: nombres con marcado, formas con atributos inyectados, cuadro de texto con script */
const P1 = "<img src=x onerror=window.__xss=1>";
const P2 = '"><svg onload=window.__xss=2>';
const P3 = "</title><script>window.__xss=3</script>";
const evil = await p.evaluate(async ({ P1, P2, P3 }) => {
  const j = await (await fetch("/api/project")).json();
  let s = JSON.stringify(j);
  s = s.replaceAll('"Productos"', JSON.stringify(P1)).replaceAll("Productos[", `'${P1}'[`);
  s = s.replaceAll('"Categoria"', JSON.stringify(P2)).replaceAll("[Categoria]", `[${P2}]`);
  const q = JSON.parse(s);
  q.name = P3;
  q.measures[P1 + " medida"] = { expression: "1", home: Object.keys(q.tables)[0] };
  q.queries = [{ name: P1 + " consulta", m: "let x = 1 in x" }];
  const pg = q.report.pages[0];
  pg.name = P1;
  const base = { filters: [], fields: { groups: [], series: [], values: [] }, interactions: {}, x: 0, y: 0, w: 4, h: 3 };
  pg.visuals.push({ ...base, id: "ev1", type: "shape", shape: "rect", fill: '"/><img src=x onerror=window.__xss=4>', stroke: '"/><img src=x onerror=window.__xss=5>', strokeWidth: '1"/><img src=x onerror=window.__xss=6>', format: {} });
  pg.visuals.push({ ...base, id: "ev2", type: "image", src: "data:image/gif;base64,R0lGODlhAQABAAAAACw=", fit: 'contain;background:url("https://evil.example/leak")', format: {} });
  pg.visuals.push({ ...base, id: "ev3", type: "textbox", html: `<b onclick="window.__xss=7">x</b><img src=x onerror=window.__xss=8><script>window.__xss=9</script><a href="javascript:window.__xss=10">l</a><svg onload=window.__xss=11>`, text: P1, format: {} });
  pg.visuals.push({ ...base, id: "ev4", type: "card", fields: { groups: [], series: [], values: [{ measure: P1 + " medida" }] }, format: { title: { text: P1 } } });
  pg.visuals.push({ ...base, id: "ev5", type: "button", btn: '"><img src=x onerror=window.__xss=12>', text: P1, fill: '"><img src=x onerror=window.__xss=13>', format: {} });
  return JSON.stringify(q);
}, { P1, P2, P3 });
await p.evaluate(async (t) => { window.__xss = 0; GDX.dirty.on = false; await openFileText("evil.binam", t); }, evil);
await settle(1200);

const bad = async (where) => {
  const r = await p.evaluate(() => ({ x: window.__xss, imgs: document.querySelectorAll('img[src="x"]').length, svgload: document.querySelectorAll("svg[onload]").length, scripts: [...document.scripts].filter((s) => !s.src).length, handlers: document.querySelectorAll("[onclick],[onerror],[onload]").length }));
  check(!r.x && r.imgs === 0 && r.svgload === 0 && r.scripts === 0 && r.handlers === 0 && dialogs.length === 0, `${where}: ningun script ni marcado inyectado ${JSON.stringify(r)}`);
};
await bad("informe (pagina con formas, imagen, cuadro de texto, boton)");

/* 2) recorrer paginas, datos, modelo y editor de consultas con esos nombres */
const npages = await p.evaluate(() => S.report.pages.length);
for (let i = 0; i < npages; i++) { await p.evaluate((i) => { S.page = i; renderAll(); }, i); await settle(350); }
await bad(`todas las paginas (${npages})`);
await p.evaluate(() => setView("data")); await settle(600); await bad("vista de datos");
await p.evaluate(() => setView("model")); await settle(900); await bad("vista de modelo");
// seleccionar la tabla y la medida para abrir el panel de propiedades (cuadros de DAX resaltado)
await p.evaluate(() => { const t = document.querySelector(".mtable, .mt-table, [data-table]"); t && t.click(); }); await settle(400);
await bad("vista de modelo con seleccion");
await p.evaluate(() => setView("report")); await settle(400);
await p.evaluate(() => { const r = [...document.querySelectorAll(".rbtn")].find((x) => /Transformar|Editor de Binam Queries|Transform/i.test(x.textContent)); r && r.click(); }); await settle(1200);
await bad("editor de Binam Queries");

/* 3) la forma conserva sus colores validos y la imagen sus ajustes validos */
await p.evaluate(() => setView("report")); await settle(300);
const shape = await p.evaluate(async () => {
  const q = JSON.parse(JSON.stringify(await (await fetch("/api/project")).json()));
  return q.report.pages[0].visuals.some((v) => v.id === "ev1");
});
check(shape, "el proyecto malicioso se abrio (los datos hostiles llegaron a la interfaz)");
const ok = await p.evaluate(() => {
  const d = document.createElement("div");
  document.body.append(d);
  const v = { type: "shape", shape: "rect", fill: "#112233", stroke: "red", strokeWidth: 2, format: {} };
  DRAW.shape(v, d);
  const g = d.querySelector("g");
  const r = g && g.getAttribute("fill") === "#112233" && g.getAttribute("stroke") === "red" && g.getAttribute("stroke-width") === "2";
  d.remove();
  return !!r;
});
check(ok, "una forma con colores validos se dibuja con ellos");

/* 4) una pagina externa no alcanza la API: ni CORS ni DNS rebinding desde el navegador */
const page2 = await ctx.newPage();
await page2.goto("about:blank");
const cross = await page2.evaluate(async (u) => {
  const r = {};
  try { const x = await fetch(u + "/api/project", { mode: "cors" }); r.cors = "leido " + x.status; } catch (e) { r.cors = "bloqueado"; }
  try { await fetch(u + "/api/project", { method: "POST", mode: "no-cors", headers: { "Content-Type": "text/plain" }, body: "{}" }); r.post = "enviado"; } catch (e) { r.post = "bloqueado"; }
  return r;
}, url);
check(cross.cors === "bloqueado", "fetch cross-origin a /api/project no puede leer la respuesta (" + cross.cors + ")");
const after = await p.evaluate(async () => (await (await fetch("/api/project")).json()).name);
check(after === P3, "un POST cross-site (no-cors) no cambio el proyecto abierto");
await page2.close();

/* 5) cabeceras de seguridad de la propia interfaz */
const h = await p.evaluate(async () => { const r = await fetch("/"); return { csp: r.headers.get("content-security-policy"), nosniff: r.headers.get("x-content-type-options"), acao: r.headers.get("access-control-allow-origin") }; });
check(/script-src 'self'/.test(h.csp || "") && h.nosniff === "nosniff" && !h.acao, "CSP con script-src 'self', nosniff y sin CORS");

await b.close();
console.log(`${pass} passed, ${fail} failed`);
