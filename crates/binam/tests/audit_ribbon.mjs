// Auditoria (solo observa, nunca falla) de las pestanas Insertar, Modelado y Ver de la cinta: existe / funciona / persiste.
//   PW_FROM=.../package.json node audit_ribbon.mjs http://localhost:8840
// Imprime "OBS pestana | boton | act | efecto". Cada boton se prueba con el ejemplo recien cargado.
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8840";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
const p = await ctx.newPage();
const errs = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errs.push(m.text()));
p.on("pageerror", (e) => errs.push(String(e)));
p.on("dialog", (d) => d.accept());
const wait = (ms = 400) => p.waitForTimeout(ms);
const fresh = async (view = "report") => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.locator('#menutabs [data-tab="Archivo"]').click(); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(600);
  if (view !== "report") { await p.locator(`#leftnav [data-view="${view}"]`).click(); await wait(500); }
};
const snap = () => p.evaluate(() => ({
  view: S.view, pages: S.report.pages.length, vis: page().visuals.length, grid: !!S.grid, snap: !!S.snap, lock: !!S.lock,
  filters: !document.querySelector("#pane-filters")?.classList.contains("collapsed"),
  panes: [...document.querySelectorAll(".rpane")].map((e) => e.id + ":" + (e.classList.contains("collapsed") || e.classList.contains("off") ? 0 : 1)).join(","),
  zoom: document.querySelector("#zoom")?.value, rep: JSON.stringify(S.report).length,
  modal: [...document.querySelectorAll(".mdl-modal")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 150)).join("|"),
  menu: [...document.querySelectorAll(".ix-menu,.mdl-menu,.dd-menu")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 150)).join("|"),
  toast: [...document.querySelectorAll(".toast")].map((e) => e.innerText).join("|"),
  models: S.model ? S.model.tables.length : 0,
}));
const tab = (t) => p.locator("#menutabs .mt", { hasText: new RegExp("^" + t + "$") }).first().click();
const btns = () => p.evaluate(() => [...document.querySelectorAll("#ribbon .rtab .rbtn")].map((e) => ({ l: e.getAttribute("aria-label"), a: e.dataset.act, g: e.closest(".rgroup")?.dataset.g })));
for (const view of ["report", "model", "data"]) {
  await fresh(view);
  const tb = await p.locator("#menutabs .mt").allInnerTexts();
  console.log(`TABS ${view} | ${tb.join(",")}`);
  for (const t of tb) {
    if (view !== "report" && !(view === "model" && t === "Inicio") ) continue;
    if (!/^(Insertar|Modelado|Ver|Inicio)$/.test(t)) continue;
    if (view === "report" && t === "Inicio") continue;
    await fresh(view); await tab(t); await wait(250);
    const bt = await btns();
    for (const x of bt) {
      await fresh(view); await tab(t); await wait(250);
      const s0 = await snap();
      await p.locator(`#ribbon .rbtn[aria-label="${x.l}"]`).first().click({ timeout: 3000 }).catch(() => {}); await wait(450);
      const s1 = await snap();
      const d = []; for (const k of Object.keys(s1)) if (s0[k] !== s1[k] && k !== "rep") d.push(`${k}=${String(s1[k]).slice(0, 140)}`);
      if (s0.rep !== s1.rep) d.push("informe-cambia");
      const stub = /aún no ha implementado|nube|no está disponible|no se puede|Binam Data es local|no usa/i.test(s1.modal + s1.toast);
      console.log(`OBS ${view}/${t} | ${x.g} | ${x.l} | ${x.a} | ${stub ? "STUB" : "ACTUA"} | ${d.join(" ; ") || "sin efecto"}`);
    }
  }
}
console.log("ERRORES", errs.length, errs.slice(0, 5).join(" || "));
await b.close();
