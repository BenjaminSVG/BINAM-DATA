// Auditoria (solo observa) de la cinta INICIO: Informe y Tabla.  node audit_home.mjs <url>
// PW_FROM=.../package.json NODE_OPTIONS=--max-old-space-size=2048 node audit_home.mjs http://localhost:8804
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8804";
const b = await chromium.launch({ channel: "msedge", headless: true });
const p = await b.newPage({ viewport: { width: 1500, height: 900 } });
const errs = [];
p.on("console", (m) => m.type() === "error" && errs.push(m.text()));
p.on("pageerror", (e) => errs.push(String(e)));
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
const rows = [];
const fresh = async (view = "report") => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.locator('#menutabs [data-tab="Archivo"]').click(); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await p.waitForTimeout(800);
  await p.locator('#menutabs [data-tab="Inicio"]').click();
  if (view !== "report") { await p.locator(`#leftnav [data-view="${view}"]`).click(); await p.waitForTimeout(500); await p.locator('#menutabs [data-tab="Inicio"]').click(); }
  errs.length = 0;
};
const snap = () => p.evaluate(() => ({
  view: S.view, nvis: S.report.pages[S.page].visuals.length, ntab: S.model.tables.length, nmeas: S.model.measures.length,
  nrel: (S.model.relationships || []).length, sel: S.sel || null, clip: window.IX && IX.clip ? IX.clip.length : 0,
  modal: [...document.querySelectorAll(".mdl-modal .md-h b")].map((e) => e.textContent).join("|"),
  modalTxt: [...document.querySelectorAll(".mdl-modal .md-b")].map((e) => e.innerText.replace(/\s+/g, " ").slice(0, 110)).join("|"),
  fb: !document.querySelector("#formulabar")?.hidden, menu: document.querySelectorAll(".ix-menu").length,
  toast: [...document.querySelectorAll(".toast,#toast")].map((e) => e.innerText).join("|"),
  fileDlg: 0, page: S.page,
}));
const list = () => p.evaluate(() => [...document.querySelectorAll("#ribbon .rtab .rbtn")].map((e) => ({
  g: e.closest(".rgroup")?.dataset.g, label: e.getAttribute("aria-label"), act: e.dataset.act, dd: !!e.querySelector(".lb svg"), dis: e.getAttribute("aria-disabled") === "true" || e.disabled || e.classList.contains("dis"),
})));
async function audit(ctx, beforeEach) {
  await fresh(ctx === "Informe" ? "report" : "data");
  const btns = await list();
  for (let i = 0; i < btns.length; i++) {
    const bt = btns[i];
    if (i) await fresh(ctx === "Informe" ? "report" : "data");
    if (beforeEach) await beforeEach();
    const a0 = await snap();
    let chooser = null; p.once("filechooser", (f) => (chooser = f));
    const loc = p.locator("#ribbon .rtab .rbtn").nth(i);
    const err = await loc.click({ timeout: 3000 }).then(() => "", (e) => "clic fallido");
    await p.waitForTimeout(700);
    const a1 = await snap(); const eff = [];
    if (chooser) eff.push("abre selector de archivos");
    if (a1.view !== a0.view) eff.push("vista->" + a1.view);
    if (a1.modal) eff.push("dialogo «" + a1.modal + "»: " + a1.modalTxt);
    if (a1.fb) eff.push("barra de formulas abierta");
    if (a1.menu) eff.push("menu emergente");
    if (a1.nvis !== a0.nvis) eff.push(`visuales ${a0.nvis}->${a1.nvis}`);
    if (a1.nmeas !== a0.nmeas) eff.push("medidas cambian");
    if (a1.ntab !== a0.ntab) eff.push("tablas cambian");
    if (a1.clip !== a0.clip) eff.push(`portapapeles ${a0.clip}->${a1.clip}`);
    if (a1.toast && a1.toast !== a0.toast) eff.push("toast: " + a1.toast.replace(/\s+/g, " ").slice(0, 70));
    if (errs.length) eff.push("ERROR consola: " + errs.slice(0, 1)[0].slice(0, 80));
    // extra: abrir menu real del caret? (solo observar si aparece algo al pulsar de nuevo)
    const stub = /^na:/.test(bt.act || "");
    rows.push({ ctx, g: bt.g, label: bt.label, act: bt.act, activado: !stub, dd: bt.dd, eff: eff.join("; ") || (err || "sin efecto observable"), real: !stub && eff.length > 0 && !(a1.modal && /todavía no está implementado|nube/i.test(a1.modalTxt)) });
    errs.length = 0;
  }
}
await audit("Informe");
await audit("Tabla");
// estados con seleccion: Cortar/Copiar/Pegar
const st = [];
await fresh("report");
const stateOf = () => p.evaluate(() => Object.fromEntries(["cut", "copy", "paste"].map((a) => { const e = document.querySelector(`#ribbon .rbtn[data-act="${a}"]`); return [a, e ? (e.getAttribute("aria-disabled") === "true" || e.classList.contains("dis") ? "desactivado" : "activado") : "ausente"]; })));
st.push(["sin seleccion", JSON.stringify(await stateOf())]);
await p.locator(".visual").first().locator(".vh, .card-val, svg").first().click({ force: true }); await p.waitForTimeout(300);
st.push(["visual seleccionado", JSON.stringify(await stateOf())]);
const n0 = await p.locator(".visual").count();
await p.click('#ribbon [data-act="copy"]'); await p.click('#ribbon [data-act="paste"]'); await p.waitForTimeout(400);
st.push(["copiar+pegar", `visuales ${n0}->${await p.locator(".visual").count()}`]);
await p.click('#ribbon [data-act="cut"]'); await p.waitForTimeout(400);
st.push(["cortar", `visuales ->${await p.locator(".visual").count()}`]);
await fresh("report"); await p.click('#ribbon [data-act="paste"]'); await p.waitForTimeout(300);
st.push(["pegar con portapapeles vacio", `visuales ${await p.locator(".visual").count()} (sin aviso: ${(await snap()).toast || "ninguno"})`]);
await b.close();
const T = rows.map((r) => `| ${r.ctx} | ${r.g} | ${r.label}${r.dd ? " (▾)" : ""} | ${r.activado ? "si" : "NO"} | ${(r.act || "").replace(/^na:.*/, "(sin accion)")} | ${r.real ? "funciona" : r.activado ? "a medias/vacio" : "informa «no disponible»"} | ${r.eff.replace(/\|/g, "/")} |`);
console.log("| Vista | Grupo | Boton | Activado | Accion | Efecto | Observaciones |\n|---|---|---|---|---|---|---|\n" + T.join("\n"));
console.log("\nEstados Cortar/Copiar/Pegar:"); st.forEach((s) => console.log("- " + s[0] + ": " + s[1]));
console.log(`\nTotal ${rows.length}; activados ${rows.filter((r) => r.activado).length}; funcionan ${rows.filter((r) => r.real).length}; desactivados ${rows.filter((r) => !r.activado).length}`);
