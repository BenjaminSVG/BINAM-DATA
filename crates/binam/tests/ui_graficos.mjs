// Cifras de los gráficos con datos grandes o muy desiguales (notes/101).  node ui_graficos.mjs <url>
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
let pass = 0, fail = 0;
const check = (ok, msg, got) => { console.log((ok ? "PASS " : "FAIL ") + msg + (ok || got === undefined ? "" : " → " + JSON.stringify(got))); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

// 2.400 categorías de 100: suman 240.000 y cada una es el 0,04 %
const grande = ["Cat,Serie,Valor,Meta", ...Array.from({ length: 2400 }, (_, i) => `P${String(i).padStart(4, "0")},${i % 2 ? "X" : "Y"},100,30`)].join("\n");

const b = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await b.newContext({ viewport: { width: 1600, height: 950 }, acceptDownloads: true });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch { /* sin almacenamiento */ } });
  const p = await ctx.newPage(), errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.goto(url);
  await p.waitForFunction(() => typeof S !== "undefined" && !!S.report);
  const load = (name, text) => p.evaluate(async ([name, text]) => { await api("POST", `/api/import/csv?name=${name}&culture=en-US`, text); await loadAll(); }, [name, text]);
  await p.evaluate(() => {
    let busy = 0; const f = window.fetch;
    window.fetch = (...a) => { busy++; return f(...a).finally(() => setTimeout(() => busy--)); };
    window.settle = async () => { for (let quiet = 0; quiet < 6;) { await new Promise((r) => setTimeout(r, 50)); quiet = busy ? 0 : quiet + 1; } };
    window.colF = (table, column) => ({ type: "column", table, column, name: column });
    window.sumF = (table, column) => ({ type: "agg", agg: "SUM", table, column, name: "SUM " + column });
    window.put = async (type, fields, format = {}) => {
      addPage(); S.page = S.report.pages.length - 1; S.sel = S.cross = null; renderAll();
      const v = norm({ id: "g" + (window.nv = (window.nv || 0) + 1), type, x: 0, y: 0, w: 12, h: 10, fields, format });
      S.report.pages[S.page].visuals.push(v); renderCanvas(); await settle(); return v.id;
    };
    window.el = (id) => document.querySelector(`.visual[data-id="${id}"] .vb`);
    window.tipOf = (e) => { TIP.hide(); e.dispatchEvent(new MouseEvent("mouseenter", { clientX: 5, clientY: 5 })); const t = TIP.el?.textContent || ""; e.dispatchEvent(new MouseEvent("mouseleave")); return t; };
  });
  await load("Grande", grande);

  // 1. circular y anillos: porcentaje sobre todas las categorías, aunque se dibujen 1.000
  for (const type of ["pie", "donut"]) {
    const r = await p.evaluate(async (type) => {
      const id = await put(type, { groups: [colF("Grande", "Cat")], values: [sumF("Grande", "Valor")] });
      return { n: el(id).querySelectorAll("path.mk").length, tip: tipOf(el(id).querySelector("path.mk")), note: el(id).querySelector(".cutnote")?.textContent || "" };
    }, type);
    check(r.n === 1000, `${type}: dibuja 1.000 porciones`, r.n);
    check(/0[.,]04 ?%/.test(r.tip), `${type}: el porcentaje es sobre las 2.400`, r.tip);
    check(/no se muestran todos/.test(r.note), `${type}: avisa del recorte`, r.note);
  }

  // 2. cascada: la barra Total suma todas las categorías
  const wf = await p.evaluate(async () => {
    const id = await put("waterfall", { groups: [colF("Grande", "Cat")], values: [sumF("Grande", "Valor")] });
    const marks = el(id).querySelectorAll("rect.mk");
    return { n: marks.length, tip: tipOf(marks[marks.length - 1]), note: el(id).querySelector(".cutnote")?.textContent || "" };
  });
  check(wf.n === 1001, "cascada: 1.000 categorías y el Total", wf.n);
  check(/Total/.test(wf.tip) && /240([.,\s]?000| mil)/.test(wf.tip), "cascada: el Total es el de las 2.400", wf.tip);
  check(/no se muestran todos/.test(wf.note), "cascada: avisa del recorte", wf.note);

  // 4. la segmentación encuentra categorías más allá de la 2.000
  const sid = await p.evaluate(async () => put("slicer", { groups: [colF("Grande", "Cat")] }, { slicer: { style: "list", search: true } }));
  const items = () => p.evaluate((id) => el(id).querySelectorAll(".sl-items label:not(.all)").length, sid);
  check((await items()) === 2000, "segmentación: pinta 2.000 valores", await items());
  check((await p.evaluate((id) => el(id).querySelector(".sl-more")?.textContent || "", sid)).includes("no se muestran todos"), "segmentación: avisa del recorte");
  await p.locator(`.visual[data-id="${sid}"] .sl-q`).fill("P2399");
  check((await items()) === 1, "segmentación: la búsqueda encuentra P2399", await items());
  check(!(await p.evaluate((id) => el(id).querySelector(".sl-items").textContent, sid)).includes("null"), "segmentación: la búsqueda no escribe «null»");

  // 5. el CSV del combinado lleva la leyenda de las columnas
  for (const type of ["combo", "combostack"]) {
    const id = await p.evaluate((type) => put(type, { groups: [colF("Grande", "Cat")], values: [sumF("Grande", "Valor")], y2: [sumF("Grande", "Meta")], series: [colF("Grande", "Serie")] }), type);
    // el archivo que de verdad se exporta
    const [file] = await Promise.all([p.waitForEvent("download"), p.evaluate((id) => OBX.exportDesktop(visual(id)), id)]);
    const [head, ...rows] = readFileSync(await file.path(), "utf8").trimEnd().split("\r\n").map((l) => l.split(","));
    const d = { cols: head.length, row: rows.find((x) => x[0] === "P0000"), n: rows.length };
    check(d.cols === 4 && JSON.stringify(d.row) === '["P0000","Y","100","30"]', `${type}: el CSV incluye la serie junto a sus valores`, d);
  }

  // 3. un negativo pequeño junto a un valor enorme no desaparece del eje
  await load("Dif", "Cat,Canal,Importe\nPositivo,Web,100\nNegativo,Tienda,-75\nEnorme,Tienda,1000000000000000");
  for (const type of ["column", "bar", "stackcol", "stackbar"]) {
    const r = await p.evaluate(async (type) => {
      const id = await put(type, { groups: [colF("Dif", "Cat")], series: [colF("Dif", "Canal")], values: [sumF("Dif", "Importe")] });
      const m = el(id).querySelector('rect.mk[data-cat="Negativo"]');
      return { mark: !!m, lo: VZ.nice(-75, 1e15).lo };
    }, type);
    check(r.mark && r.lo < 0, `${type}: el negativo tiene marca y el eje baja de cero`, r);
  }

  // 6. sin separador decimal huérfano antes de «%»
  for (const type of ["pie", "donut"]) {
    const t = await p.evaluate(async (type) => tipOf(el(await put(type, { groups: [colF("Dif", "Canal")], values: [sumF("Dif", "Importe")] })).querySelector("path.mk")), type);
    check(/100 ?%/.test(t) && !/\d[.,]\s?%/.test(t), `${type}: «100 %» sin separador suelto`, t);
  }

  check(errors.length === 0, "sin errores de página", errors.slice(0, 5));
} finally { await b.close(); }
console.log(`${pass} passed, ${fail} failed`);
