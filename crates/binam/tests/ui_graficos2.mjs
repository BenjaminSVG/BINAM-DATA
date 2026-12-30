// Errores de gráficos de la nota 103.  node ui_graficos2.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
let pass = 0, fail = 0;
const check = (ok, msg, got) => { console.log((ok ? "PASS " : "FAIL ") + msg + (ok || got === undefined ? "" : " → " + JSON.stringify(got))); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

const banco = ["Region,Prod,Ventas", ...Array.from({ length: 48 }, (_, i) => `${["Norte", "Sur", "Este", "Oeste"][i % 4]},${"ABC"[i % 3]},${((i * 37) % 101) + 10}`)].join("\n");
const grande = ["Cat,Valor", ...Array.from({ length: 2400 }, (_, i) => `P${String(i).padStart(4, "0")},100`)].join("\n");

// 2.100 zonas (más que las 2.000 filas pintadas), cada una con su ciudad y su tienda
const hondo = ["Zona,Ciudad,Tienda,Ventas", ...Array.from({ length: 2100 }, (_, i) => { const k = String(i).padStart(4, "0"); return `Z${k},C${k},T${k},${i + 1}`; })].join("\n");

const b = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await b.newContext({ viewport: { width: 1600, height: 950 } });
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
    window.C = (table, column) => ({ type: "column", table, column, name: column });
    window.AG = (table, column) => ({ type: "agg", agg: "SUM", table, column, name: "SUM " + column });
    window.newPage = () => { addPage(); S.page = S.report.pages.length - 1; S.sel = S.cross = null; renderAll(); };
    window.put = async (type, fields, format = {}, y = 0) => {
      const v = norm({ id: "g" + (window.nv = (window.nv || 0) + 1), type, x: 0, y, w: 8, h: 9, fields, format });
      S.report.pages[S.page].visuals.push(v); renderCanvas(); await settle(); return v.id;
    };
    window.el = (id) => document.querySelector(`.visual[data-id="${id}"] .vb`);
    window.set = async (id, format) => { const v = visual(id); Object.assign(v.format, format); redrawVisual(v); await settle(); };
  });
  const fresh = () => p.evaluate(() => newPage());
  const vis = (id) => p.locator(`.visual[data-id="${id}"]`);
  const idle = () => p.evaluate(() => settle());
  await load("Banco", banco);
  await load("Grande", grande);

  // A1: el buscador que sale por defecto encuentra valores más allá de los 2.000 pintados
  for (const style of ["list", "dropdown"]) {
    await fresh();
    const id = await p.evaluate((style) => put("slicer", { groups: [C("Grande", "Cat")] }, { slicer: { style } }), style);
    if (style === "dropdown") { await vis(id).locator(".sl-dd").click(); await idle(); }
    check((await vis(id).locator(".ix-ss").count()) === 1, `${style}: un solo buscador por defecto`);
    await vis(id).locator(".ix-ss").fill("P2399");
    const found = await vis(id).locator("label:not(.all)").allTextContents();
    check(found.length === 1 && found[0] === "P2399", `${style}: encuentra P2399`, found.slice(0, 3));
    await vis(id).locator(".ix-ss").fill("");
    check((await vis(id).locator("label:not(.all)").count()) === 2000, `${style}: al vaciar vuelve la lista`);
  }

  // jerarquía con más de 2.000 filas: la búsqueda llega a cualquier nivel y el recorte se avisa
  await load("Hondo", hondo);
  for (const style of ["list", "dropdown"]) {
    await fresh();
    const [id, total] = await p.evaluate(async (style) => [await put("slicer", { groups: [C("Hondo", "Zona"), C("Hondo", "Ciudad"), C("Hondo", "Tienda")] }, { slicer: { style } }), await put("card", { values: [AG("Hondo", "Ventas")] }, {}, 10)], style);
    const open = async () => { if (style === "dropdown" && !(await vis(id).locator(".sl-list").count())) { await vis(id).locator(".sl-dd").click(); await idle(); } };
    const rows = () => vis(id).locator(".slh-row label").allTextContents();
    const q = () => vis(id).locator('input[type="search"]');
    await open();
    check((await rows()).length === 2000 && (await vis(id).locator(".sl-more").count()) === 1, `jerarquía ${style}: 2.000 filas y aviso`, (await rows()).length);
    for (const [text, path] of [["Z2099", ["Z2099"]], ["C2098", ["Z2098", "C2098"]], ["t2097", ["Z2097", "C2097", "T2097"]]]) {
      await q().fill(text);
      check(JSON.stringify(await rows()) === JSON.stringify(path) && (await vis(id).locator(".sl-more").count()) === 0, `jerarquía ${style}: encuentra ${text}`, (await rows()).slice(0, 4));
    }
    await vis(id).locator(".slh-row input").last().click(); await idle();
    check(/^2[.,]?098$|^2\.10 mil$|^2 mil$/.test(await vis(total).locator(".card-val").textContent()), `jerarquía ${style}: filtra por la tienda hallada`, await vis(total).locator(".card-val").textContent());
  }

  // A2: desmarcar un hijo de un padre marcado deja marcados los hermanos
  await fresh();
  const [hs, hc] = await p.evaluate(async () => [await put("slicer", { groups: [C("Banco", "Region"), C("Banco", "Prod")] }), await put("card", { values: [AG("Banco", "Ventas")] }, {}, 10)]);
  const card = () => vis(hc).locator(".card-val").textContent();
  const box = (lv, text) => vis(hs).locator(`.slh-row[data-lv="${lv}"] label`, { hasText: text }).locator("input").first();
  await vis(hs).locator('button[aria-label="Expandir Este"]').click();
  await box(0, "Este").click(); await idle();
  check((await card()) === "777", "jerarquía: Este = 777", await card());
  await box(1, "A").click(); await idle();
  const marks = [await box(0, "Este").evaluate((e) => e.indeterminate), await box(1, "A").isChecked(), await box(1, "B").isChecked(), await box(1, "C").isChecked()];
  check(JSON.stringify(marks) === "[true,false,true,true]", "jerarquía: Este parcial, B y C marcados", marks);
  const bc = banco.split("\n").slice(1).map((l) => l.split(",")).filter((r) => r[0] === "Este" && r[1] !== "A").reduce((s, r) => s + +r[2], 0);
  check((await card()) === String(bc), "jerarquía: la tarjeta suma solo B y C", { got: await card(), want: bc });

  // A3: las unidades de presentación conservan el formato elegido
  await fresh();
  const u = await p.evaluate(() => put("card", { values: [AG("Banco", "Ventas")] }));
  // El separador y la posición del símbolo salen de la cultura regional (NUM_LOC), como en el formateador (charts.js, fv): cifra con el formato elegido + « mil».
  const want = await p.evaluate(() => {
    const n = (x, o) => x.toLocaleString(NUM_LOC, { useGrouping: "always", ...o });
    const d = (k) => ({ minimumFractionDigits: k, maximumFractionDigits: k });
    return { eur: n(2.826, { style: "currency", currency: "EUR", ...d(1) }) + " mil", pct: n(282600, { maximumFractionDigits: 1 }) + " %", dec2: n(2.826, d(2)) + " mil", int: n(3, d(0)) + " mil" };
  });
  for (const [num, text] of Object.entries(want)) {
    await p.evaluate(([u, num]) => set(u, { numbers: { num, units: "k" } }), [u, num]);
    const t = await vis(u).locator(".card-val").textContent();
    check(t === text, `unidades en miles con formato ${num}`, { got: t, want: text });
  }

  // M1: copiar y pegar conserva el orden elegido
  await fresh();
  const co = await p.evaluate(() => put("column", { groups: [C("Banco", "Region")], values: [AG("Banco", "Ventas")] }));
  const copy = await p.evaluate(async (co) => {
    visual(co)._o = { col: 0, desc: true }; redrawVisual(visual(co)); await settle();
    IX.select([co]); IX.act.copy(); IX.act.paste(); await settle();
    const v = S.report.pages[S.page].visuals.find((x) => x.id !== co);
    return { sort: v.sort, names: v._names, orig: visual(co)._names };
  }, co);
  check(copy.sort?.desc === true && JSON.stringify(copy.names) === JSON.stringify(copy.orig), "pegar: mismo orden que el original", copy);

  // M2: «Llamada» funciona en la tarjeta con categorías
  await fresh();
  const mc = await p.evaluate(() => put("card", { groups: [C("Banco", "Region")], values: [AG("Banco", "Ventas")] }));
  await p.evaluate((mc) => set(mc, { callout: { color: "#ff00ff", size: 60 } }), mc);
  const st = await vis(mc).locator(".mrc-v").first().evaluate((e) => [e.style.color, e.style.fontSize]);
  check(st[0] === "rgb(255, 0, 255)" && st[1] === "60px", "tarjeta con categorías: color y tamaño de llamada", st);

  // M3: el interruptor de la leyenda del treemap dice lo que se ve (Desktop no la dibuja por defecto)
  await fresh();
  const tm = await p.evaluate(() => put("treemap", { groups: [C("Banco", "Region")], series: [C("Banco", "Prod")], values: [AG("Banco", "Ventas")] }));
  const leg = () => vis(tm).locator(".vlegend .li").count();
  check((await p.evaluate((tm) => fo(visual(tm), "legend", "show"), tm)) === false && (await leg()) === 0, "treemap: sin leyenda y apagada en el panel");
  await p.evaluate((tm) => set(tm, { legend: { show: true } }), tm);
  check((await leg()) === 4, "treemap: se enciende a la primera", await leg());

  // M4: Inicio mayor que Fin (o fuera de los datos) no vacía el gráfico
  await fresh();
  const ax = await p.evaluate(() => put("column", { groups: [C("Banco", "Region")], values: [AG("Banco", "Ventas")] }));
  for (const yAxis of [{ start: 800, end: 100 }, { start: 5000 }, { end: -5 }]) {
    await p.evaluate(([ax, yAxis]) => set(ax, { yAxis }), [ax, yAxis]);
    const hs_ = await vis(ax).locator("rect.mk").evaluateAll((l) => l.map((e) => +e.getAttribute("height")));
    check(hs_.length === 4 && hs_.every((x) => x > 20), "eje con límites inválidos " + JSON.stringify(yAxis), hs_);
  }

  // B1: el interruptor del encabezado dice lo mismo que se ve y lo oculta a la primera
  await fresh();
  const sh = await p.evaluate(() => put("slicer", { groups: [C("Banco", "Region")] }));
  check((await p.evaluate((sh) => fo(visual(sh), "slhdr", "show"), sh)) === true && (await vis(sh).locator(".pbi-slicer-header").count()) === 1, "encabezado: visible y marcado");
  await p.evaluate((sh) => set(sh, { slhdr: { show: false } }), sh);
  check((await vis(sh).locator(".pbi-slicer-header").count()) === 0, "encabezado: se oculta");

  // formato de un .pbix de Desktop: color por categoría con una sola serie y línea constante con selector propio
  await fresh();
  const pb = await p.evaluate(async () => {
    const id = await put("column", { groups: [C("Banco", "Region")], values: [AG("Banco", "Ventas")] });
    const lit = (Value) => ({ expr: { Literal: { Value } } });
    visual(id).pbi = { visualType: "clusteredColumnChart", objects: {
      dataPoint: [{ properties: { fill: { solid: { color: lit("'#ff0000'") } } }, selector: { data: [{ scopeId: { Comparison: { Right: { Literal: { Value: "'Sur'" } } } } }] } }],
      y1AxisReferenceLine: [{ properties: { show: lit("true"), value: lit("5000D") }, selector: { id: "1" } }],
    } };
    redrawVisual(visual(id)); await settle(); return id;
  });
  const fills = await vis(pb).locator("rect.mk").evaluateAll((l) => l.map((e) => e.getAttribute("fill")));
  check(fills.filter((f) => f === "#ff0000").length === 1 && fills.length === 4, "pbix: solo la categoría Sur en rojo", fills);
  check((await vis(pb).textContent()).match(/5[.,]000|5 mil/) !== null, "pbix: se dibuja la línea constante", await vis(pb).textContent());

  // unidades como Desktop 2.161: eje de mil en mil en «mil»; medidor con la unidad propia de cada cifra
  await fresh();
  await load("Uni", "Cat,Valor\nA,2800\nB,900");
  await fresh();
  const [ue, ug, um] = await p.evaluate(async () => [
    await put("column", { groups: [C("Uni", "Cat")], values: [AG("Uni", "Valor")] }, { yAxis: { start: 0, end: 3000 } }),
    await put("gauge", { values: [AG("Uni", "Valor")] }, { gauge: { min: 0, max: 20000, target: 8000 } }, 10),
    await put("gauge", { values: [AG("Uni", "Valor")] }, { gauge: { min: 0, max: 500000000 } }, 20)]);
  const txt = async (id) => (await vis(id).locator("svg text").allTextContents()).join("|");
  check(/1 mil\|2 mil\|3 mil/.test(await txt(ue)), "eje de mil en mil: en miles", await txt(ue));
  const g = await txt(ug);
  check(/0[.,]00 mil\|20[.,]00 mil\|3[.,]?700\|8[.,]?000/.test(g), "medidor: extremos en miles, valor y objetivo sin unidad", g);
  check(/\|3[.,]?700$/.test(await txt(um)), "medidor de cientos de millones: el valor pequeño no se escribe en millones", await txt(um));

  // informes con tema base Fluent2: ejes, leyenda, etiquetas, tabla y segmentación de botones como el PDF de Desktop
  await load("Flu", "Cat,Valor,Otro\nA,712000,10\nB,551000,143\nC,661000,-87");
  await load("Peq", "Cat,Valor\nA,20700\nB,200");
  await fresh();
  const flu = await p.evaluate(async () => {
    S.report.pbi = { ...S.report.pbi, baseTheme: { name: "Fluent2-CY26SU08" } };
    const pbi = async (type, fields, visualType, format, y) => { const id = await put(type, fields, format, y); visual(id).pbi = { visualType }; redrawVisual(visual(id)); await settle(); return id; };
    const g = { groups: [C("Flu", "Cat")], values: [AG("Flu", "Valor")] };
    return {
      line: await pbi("line", g, "lineChart", {}, 0), donut: await pbi("donut", g, "donutChart", { labels: { show: true } }, 9),
      table: await pbi("table", g, "tableEx", {}, 18), bar: await pbi("bar", { groups: [C("Peq", "Cat")], values: [AG("Peq", "Valor")] }, "barChart", { labels: { show: true } }, 27),
      slicer: await pbi("slicer", { groups: [C("Flu", "Cat")] }, "advancedSlicerVisual", { title: { show: false }, slicer: { style: "tiles" } }, 36),
    };
  });
  const texts = async (id) => (await vis(id).locator("svg text").allTextContents()).join("|");
  const ys = await vis(flu.line).evaluate((e) => { const d = [...e.querySelectorAll("svg path, svg polyline")].map((x) => x.getBBox()).sort((a, b) => b.height - a.height)[0]; return [d.height, e.querySelector("svg").getBBox().height]; });
  check(!/800 mil|0[.,]8 mill/.test(await texts(flu.line)), "línea importada: el eje acaba en el dato", await texts(flu.line));
  check(ys[0] > ys[1] * 0.5, "línea importada: el trazo ocupa el área", ys);
  check(/712([.,]0)? ?(mil |mil\b|K)/.test(await texts(flu.donut)), "anillo Fluent2: miles, no millones", await texts(flu.donut));
  check((await vis(flu.donut).locator(".vlegend .lt").count()) === 0, "anillo Fluent2: leyenda sin título");
  const tw = await vis(flu.table).evaluate((e) => e.querySelector("table").getBoundingClientRect().width / e.getBoundingClientRect().width);
  check(tw > 0.9, "tabla Fluent2: las columnas llenan el ancho", tw);
  check(/20[.,]7 mil|20[.,]7K/.test(await texts(flu.bar)), "etiquetas Fluent2: un decimal con dos cifras enteras", await texts(flu.bar));
  check((await vis(flu.slicer).locator(".pbi-slicer-header").count()) === 0, "segmentación de botones sin título: sin encabezado");
  await p.evaluate(() => { delete S.report.pbi.baseTheme; });

  check(errors.length === 0, "sin errores de página", errors.slice(0, 5));
} finally { await b.close(); }
console.log(`${pass} passed, ${fail} failed`);
