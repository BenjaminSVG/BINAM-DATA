// Errores de la nota 104: totales de IA y mapas, «cuantos» y aviso del Gantt.  node ui_qa_totales.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
let pass = 0, fail = 0;
const check = (ok, msg, got) => { console.log((ok ? "PASS " : "FAIL ") + msg + (ok || got === undefined ? "" : " → " + JSON.stringify(got))); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

const paises = ["Pais,Canal,Valor", "Chile,Web,10", "Chile,Tienda,30", "Peru,Web,50", "Peru,Tienda,90"].join("\n");
const tareas = ["Tarea,Inicio,Fin", "A,2026-01-01,2026-02-01", "B,2026-02-01,2026-03-01", "C,2026-05-01,2026-04-01", "D,2026-03-01,2026-04-01"].join("\n");

const b = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await b.newContext({ viewport: { width: 1600, height: 950 } });
  await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch { /* sin almacenamiento */ } });
  const p = await ctx.newPage(), errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.goto(url);
  await p.waitForFunction(() => typeof S !== "undefined" && !!S.report);
  await p.evaluate(() => {
    let busy = 0; const f = window.fetch;
    window.fetch = (...a) => { busy++; return f(...a).finally(() => setTimeout(() => busy--)); };
    window.settle = async () => { for (let quiet = 0; quiet < 6;) { await new Promise((r) => setTimeout(r, 50)); quiet = busy ? 0 : quiet + 1; } };
    window.put = async (type, fields, format = {}) => {
      addPage(); S.page = S.report.pages.length - 1; S.sel = S.cross = null; renderAll();
      const v = norm({ id: "q" + (window.nv = (window.nv || 0) + 1), type, x: 0, y: 0, w: 10, h: 10, fields, format });
      S.report.pages[S.page].visuals.push(v); renderCanvas(); await settle(); return v.id;
    };
  });
  const vis = (id) => p.locator(`.visual[data-id="${id}"]`);

  // A4: el total es el de la medida sin agrupar (proyecto de ejemplo)
  const cardText = { "Margen %": "36,4 %", Ventas: "2,73 mill." };
  for (const name of ["Margen %", "Clientes activos", "Ventas"]) {
    const { qa, card, smart, want } = await p.evaluate(async (name) => {
      const tables = S.model.tables, m = S.model.measures.find((m) => m.name === name);
      const cat = tables.find((t) => t.columns.some((c) => c.name === "Categoria"));
      const fields = { groups: [{ type: "column", table: cat.name, column: "Categoria", name: "Categoria" }], values: [{ type: "measure", table: m.home, name }] };
      const card = await put("card", { values: fields.values }), smart = await put("smart", structuredClone(fields));
      const want = document.querySelector(`.visual[data-id="${smart}"] .smart .nv:nth-of-type(2)`)?.textContent;
      const qa = await put("qa", structuredClone(fields));
      S.page = S.report.pages.length - 3; renderAll(); await settle();
      const value = document.querySelector(`.visual[data-id="${card}"] .card-val`).textContent;
      S.page = S.report.pages.length - 1; renderAll(); await settle();
      return { qa, card: value, smart, want };
    }, name);
    if (cardText[name]) check(card === cardText[name], `formato de la tarjeta de ${name}`, card);
    const ask = async (q) => { await vis(qa).locator("input.qi").fill(q); await vis(qa).locator("input.qi").press("Enter"); return vis(qa).locator(".qa-a").textContent(); };
    const total = await ask(`total de ${name}`);
    check(total === `El total de ${name} es ${card}${card.endsWith(".") ? "" : "."}`, `total de ${name} = tarjeta`, { total, card });
    check(want === card, `narrativa: total de ${name} = tarjeta`, { want, card });
    // M1
    for (const q of ["cuantos Categoria", "cuántos Categoria hay", "numero de Categoria"]) {
      const a = await ask(q);
      check(a === "Hay 3 valores de Categoria.", `${q} (${name})`, a);
    }
    for (const q of [`total de ${name}`, `promedio de ${name}`, `Categoria con mayor ${name}`, `Categoria con menor ${name}`]) {
      const a = await ask(q);
      check(a.endsWith(".") && !a.endsWith(".."), `un solo punto: ${q}`, a);
    }
  }

  await p.evaluate(async ([paises, tareas]) => {
    await api("POST", "/api/import/csv?name=Paises&culture=en-US", paises);
    await api("POST", "/api/import/csv?name=Tareas&culture=en-US", tareas);
    await loadAll();
  }, [paises, tareas]);

  // mapa con leyenda: la ubicación muestra la medida (promedio 20 y 70), no la suma de las series
  const map = await p.evaluate(() => {
    const C = (column) => ({ type: "column", table: "Paises", column, name: column });
    return put("filledmap", { groups: [C("Pais")], series: [C("Canal")], values: [{ type: "agg", agg: "AVERAGE", table: "Paises", column: "Valor", name: "Valor" }] }, { labels: { show: true } });
  });
  const labels = (await vis(map).locator("text.mlabel").allTextContents()).map((x) => parseFloat(x)).sort((a, b) => a - b);
  check(JSON.stringify(labels) === "[20,70]", "mapa con leyenda: etiquetas sin sumar series", labels);

  // B1: el Gantt avisa de las tareas omitidas
  const gantt = await p.evaluate(() => {
    const C = (column) => ({ type: "column", table: "Tareas", column, name: column });
    return put("gantt", { groups: [C("Tarea")], startDate: [C("Inicio")], endDate: [C("Fin")] });
  });
  const skip = await vis(gantt).locator(".gantt-skip").allTextContents();
  check((await vis(gantt).locator(".gantt-task").count()) === 3 && skip.length === 1 && skip[0].startsWith("Se omitió 1 tarea"), "Gantt: tres barras y aviso de una omitida", skip);

  check(errors.length === 0, "sin errores de página", errors.slice(0, 5));
} finally { await b.close(); }
console.log(`${pass} passed, ${fail} failed`);
