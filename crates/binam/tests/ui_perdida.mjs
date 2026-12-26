// Errores de interfaz de notes/99: nada reemplaza el informe sin preguntar, y diálogos/rótulos.  node ui_perdida.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9031";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 700) => p.waitForTimeout(ms);
const ev = (f) => p.evaluate(f);
const pages = () => ev(() => S.report.pages.length);
const asks = () => p.locator("#close-cancel").count();
// ejemplo recién cargado más una página sin guardar
const dirtySample = async () => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt"); await wait();
  await ev(() => ACT.sample()); await p.waitForSelector(".visual .card-val"); await wait();
  await ev(() => { S.report.pages.push({ id: "pn", name: "Nueva", visuals: [] }); saveReport(); renderPages(); });
  await wait();
};
// cada reemplazo pregunta; Cancelar y Escape conservan todo y «No guardar» reemplaza
const guarded = async (name, run, replaced) => {
  await dirtySample();
  const before = await pages();
  for (const how of ["Cancelar", "Escape"]) {
    await run(); await wait(300);
    check((await asks()) === 1, `${name}: pregunta antes de reemplazar (${how})`);
    if (how === "Escape") { await p.locator("#close-cancel").focus(); await p.keyboard.press("Escape"); } else await p.click("#close-cancel");
    await wait(300);
    check((await pages()) === before && (await ev(() => GDX.dirty.on && S.model.tables.length > 0)), `${name}: ${how} conserva el informe`);
  }
  await run(); await wait(300);
  await p.click("#close-discard"); await wait(1500);
  check(await ev(replaced), `${name}: «No guardar» reemplaza el informe`);
};
const blankCard = async () => { await ev(() => START.show()); await p.click("#st-card-blank"); };
await guarded("Informe en blanco", blankCard, () => S.model.tables.length === 0 && S.report.pages.length === 1);
await guarded("Cargar ejemplo", () => ev(() => { ACT.sample(); }), () => S.report.pages.length === 3 && !GDX.dirty.on);
// dos páginas vacías, sin datos: también se sustituyen
await ev(() => { S.report.pages.push({ id: "p2", name: "Página 2", visuals: [] }); saveReport(); });
await wait(); await blankCard(); await wait(300);
if (await asks()) await p.click("#close-discard");
await wait(1500);
check((await pages()) === 1 && !(await ev(() => GDX.dirty.on)), "Informe en blanco no conserva las páginas vacías del anterior");
await guarded("Cerrar informe", () => ev(() => { ACT.closereport(); }), () => S.model.tables.length === 0 && START.visible() && !S.opened);
await p.keyboard.press("Escape"); await wait(300);
check(await ev(() => START.visible()), "tras cerrar, Escape no vuelve a ningún informe");
// cancelar «Nueva relación» vuelve al administrador
await ev(() => ACT.sample()); await p.waitForSelector(".visual .card-val"); await wait();
await ev(() => ACT.relations()); await wait(300);
for (const how of ["Cancelar", "Escape"]) {
  await p.click("#rel-new"); await p.waitForSelector("#rel-cancel"); await wait(300);
  if (how === "Escape") await p.keyboard.press("Escape"); else await p.click("#rel-cancel");
  await wait(300);
  check((await p.locator('.mdl-modal[aria-label="Administrar relaciones"]').count()) === 1, `${how} en «Nueva relación» vuelve al administrador`);
}
// el nombre del producto lleva espacio en la cinta
await p.goto(url); await p.waitForSelector("#menutabs .mt"); await wait();
await p.click('#menutabs [data-tab="Archivo"]'); await wait(300);
check(/Extensiones de\s+Binam Data/.test(await p.locator('#ribbon [data-act="obxext"]').innerText()), "Exportar: «Extensiones de Binam Data»");

console.log(`${pass} passed, ${fail} failed`);
if (errors.length) { console.log("FAIL errores de página: " + errors.join(" | ")); process.exitCode = 1; }
await b.close();
