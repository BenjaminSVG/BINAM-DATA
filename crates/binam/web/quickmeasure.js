"use strict";
/* Binam Data Medida rápida: panel lateral (como Desktop 2.159, ver notes/08-inicio-medido.md y private/ref/s3/q_*).
   Categorías, cálculos, etiquetas y el DAX/nombre de los cálculos MEDIDOS salen de las capturas. Donde Desktop no mostró el DAX
   (cálculos de tiempo, filtros, media ponderada, correlación, estrellas, parte truncada de Lista concatenada y la rama
   «no generar espacios en blanco») se usa DAX estándar equivalente y se marca «DAX no medido». */

const QM = (() => {
  const q = (n) => "'" + String(n).replace(/'/g, "''") + "'";
  const cref = (f) => q(f.table) + "[" + f.column.replace(/\]/g, "]]") + "]";
  const fname = (f) => f.column || f.name;
  const AGGS = [["SUM", "Suma"], ["AVERAGE", "Promedio"], ["MIN", "Mínimo"], ["MAX", "Máximo"], ["COUNT", "Recuento"], ["DISTINCTCOUNT", "Recuento (distinto)"]];
  const defAgg = (f) => { // agregación por defecto: propiedad «Resumir por» del modelo o suma
    const m = ((S.model.meta || {}).cols || {})[f.table + "[" + f.column + "]"], s = String((m && m.summarize) || "").toLowerCase();
    return { sum: "SUM", average: "AVERAGE", avg: "AVERAGE", min: "MIN", max: "MAX", count: "COUNT", distinctcount: "DISTINCTCOUNT", countd: "DISTINCTCOUNT" }[s] || "SUM";
  };
  const vx = (z) => (z.f.kind === "measure" ? "[" + z.f.name + "]" : (z.agg || defAgg(z.f)) + "(" + cref(z.f) + ")");
  const ind = (s, n = 1) => s.split("\n").map((l) => "    ".repeat(n) + l).join("\n");
  const dateCol = (z) => cref(z.f);
  const DATE_ERR = tr("Solo se admiten jerarquías de fechas automáticas o columnas de fecha principales.");
  // columna de fecha principal: la de una tabla marcada como tabla de fechas
  const isMainDate = (f) => f.kind === "column" && (((S.model.meta || {}).tables || {})[f.table] || {}).date === f.column;

  const BASE = { id: "base", label: tr("Valor base"), type: "value" };
  const CAT = { id: "cat", label: tr("Categoría"), type: "cat" };
  const DATE = { id: "date", label: tr("Fecha"), type: "date" };
  const BLANKS = { id: "blank", label: tr("Espacios en blanco"), type: "sel", opts: [tr("Generar espacios en blanco en el resultado"), tr("No generar espacios en blanco en el resultado")] };
  const NPER = { id: "n", label: tr("Número de períodos"), type: "num", def: 1 };
  const byCat = (fn) => (p) => { const c = "KEEPFILTERS(VALUES(" + cref(p.cat.f) + "))"; return fn + "(\n    " + c + ",\n    CALCULATE(" + vx(p.base) + ")\n)"; };
  const ytd = (fn, tag) => (p) => ({ name: `${fname(p.base.f)} ${tag}`, expr: `CALCULATE(\n    ${vx(p.base)},\n    ${fn}(${dateCol(p.date)})\n)` }); // DAX no medido
  const chg = (unit, tag) => (p) => ({ name: `${fname(p.base.f)} ${tag}`, expr: `VAR __PREV_PERIOD =\n    CALCULATE(\n        ${vx(p.base)},\n        DATEADD(${dateCol(p.date)}, -${Math.max(1, Math.round(+p.n || 1))}, ${unit})\n    )\nRETURN\n    IF(\n        NOT ISBLANK(__PREV_PERIOD),\n        DIVIDE(${vx(p.base)} - __PREV_PERIOD, __PREV_PERIOD)\n    )` }); // DAX no medido

  const CALCS = [
    [tr("Agregado por categoría"), [
      { name: tr("Promedio por categoría"), desc: tr("Permite calcular el promedio del valor base de la categoría."), params: [BASE, CAT], gen: (p) => ({ name: `Promedio de ${fname(p.base.f)} por ${fname(p.cat.f)}`, expr: byCat("AVERAGEX")(p) }) },
      { name: tr("Varianza por categoría"), desc: tr("Permite calcular la varianza del valor base de la categoría."), params: [BASE, CAT], gen: (p) => ({ name: `desviación de ${fname(p.base.f)} por ${fname(p.cat.f)}`, expr: byCat("VARX.P")(p) }) },
      { name: tr("Valor máximo por categoría"), params: [BASE, CAT], gen: (p) => ({ name: `${fname(p.base.f)} máx. por ${fname(p.cat.f)}`, expr: byCat("MAXX")(p) }) },
      { name: tr("Valor mínimo por categoría"), params: [BASE, CAT], gen: (p) => ({ name: `${fname(p.base.f)} mín. por ${fname(p.cat.f)}`, expr: byCat("MINX")(p) }) },
      { name: tr("Media ponderada por categoría"), params: [BASE, { id: "w", label: tr("Peso"), type: "value" }, CAT], // DAX no medido
        gen: (p) => { const c = "KEEPFILTERS(VALUES(" + cref(p.cat.f) + "))"; return { name: `Media ponderada de ${fname(p.base.f)} por ${fname(p.cat.f)}`, expr: `DIVIDE(\n    SUMX(\n        ${c},\n        CALCULATE(${vx(p.base)}) * CALCULATE(${vx(p.w)})\n    ),\n    SUMX(\n        ${c},\n        CALCULATE(${vx(p.w)})\n    )\n)` }; } },
    ]],
    ["Filtros", [
      { name: "Valor filtrado", params: [BASE, { id: "flt", label: tr("Filtro"), type: "filter" }], // DAX no medido
        gen: (p) => ({ name: `${fname(p.base.f)} filtrado por ${fname(p.flt.f)}`, expr: `CALCULATE(\n    ${vx(p.base)},\n    KEEPFILTERS(${cref(p.flt.f)} = ${p.flt.lit})\n)` }) },
      { name: tr("Diferencia respecto al valor filtrado"), params: [BASE, BLANKS, { id: "flt", label: tr("Filtro"), type: "filter" }], // DAX no medido
        gen: (p) => ({ name: `Diferencia de ${fname(p.base.f)} respecto a ${fname(p.flt.f)}`, expr: `VAR __BASELINE_VALUE =\n    CALCULATE(${vx(p.base)}, KEEPFILTERS(${cref(p.flt.f)} = ${p.flt.lit}))\nVAR __MEASURE_VALUE = ${vx(p.base)}\nRETURN\n` + (p.blank ? ind("__MEASURE_VALUE - __BASELINE_VALUE") : ind("IF(\n    NOT ISBLANK(__MEASURE_VALUE),\n    __MEASURE_VALUE - __BASELINE_VALUE\n)")) }) },
      { name: tr("Diferencia porcentual respecto al valor filtrado"), params: [BASE, BLANKS, { id: "flt", label: tr("Filtro"), type: "filter" }], // DAX no medido
        gen: (p) => ({ name: `Diferencia porcentual de ${fname(p.base.f)} respecto a ${fname(p.flt.f)}`, expr: `VAR __BASELINE_VALUE =\n    CALCULATE(${vx(p.base)}, KEEPFILTERS(${cref(p.flt.f)} = ${p.flt.lit}))\nVAR __MEASURE_VALUE = ${vx(p.base)}\nRETURN\n` + (p.blank ? ind("IF(\n    NOT ISBLANK(__MEASURE_VALUE),\n    DIVIDE(__MEASURE_VALUE - __BASELINE_VALUE, __BASELINE_VALUE)\n)") : ind("DIVIDE(__MEASURE_VALUE - __BASELINE_VALUE, __BASELINE_VALUE)")) }) },
      { name: tr("Ventas de los nuevos clientes"), params: [{ id: "amt", label: tr("Importe de venta"), type: "value" }, { id: "cust", label: tr("Id. de cliente"), type: "any" }, DATE], // DAX no medido
        gen: (p) => ({ name: `Ventas de los nuevos clientes de ${fname(p.amt.f)}`, expr: `CALCULATE(\n    ${vx(p.amt)},\n    FILTER(\n        VALUES(${cref(p.cust.f)}),\n        CALCULATE(MIN(${dateCol(p.date)}), ALL(${dateCol(p.date)})) >= MIN(${dateCol(p.date)})\n    )\n)` }) },
    ]],
    [tr("Inteligencia de tiempo"), [
      { name: tr("Total anual hasta la fecha"), params: [BASE, DATE], gen: ytd("DATESYTD", "YTD") },
      { name: tr("Total trimestral hasta la fecha"), params: [BASE, DATE], gen: ytd("DATESQTD", "QTD") },
      { name: tr("Total mensual hasta la fecha"), params: [BASE, DATE], gen: ytd("DATESMTD", "MTD") },
      { name: tr("Cambio de año a año"), params: [BASE, DATE, NPER], gen: chg("YEAR", "YoY") },
      { name: tr("Cambio de trimestre a trimestre"), params: [BASE, DATE, NPER], gen: chg("QUARTER", "QoQ") },
      { name: "Cambio mes a mes", desc: tr("Permite calcular el cambio mes a mes del valor base."), params: [BASE, DATE, NPER], gen: chg("MONTH", "MoM") },
      { name: "Media acumulada", params: [BASE, DATE, { id: "per", label: tr("Período"), type: "sel", opts: ["Años", "Trimestres", "Meses", "Días"], def: 1 }, { id: "n", label: tr("Períodos anteriores"), type: "num", def: 1 }], // DAX no medido
        gen: (p) => ({ name: `Media acumulada de ${fname(p.base.f)}`, expr: `AVERAGEX(\n    DATESINPERIOD(${dateCol(p.date)}, MAX(${dateCol(p.date)}), -${Math.max(1, Math.round(+p.n || 1))}, ${["YEAR", "QUARTER", "MONTH", "DAY"][p.per]}),\n    CALCULATE(${vx(p.base)})\n)` }) },
    ]],
    ["Totales", [
      { name: "Total acumulado", params: [BASE, { id: "fld", label: tr("Campo"), type: "field" }, { id: "dir", label: tr("Dirección"), type: "sel", opts: ["Ascendente", "Descendente"] }],
        gen: (p) => ({ name: `Total acumulado de ${fname(p.base.f)} en ${fname(p.fld.f)}`, expr: `CALCULATE(\n    ${vx(p.base)},\n    FILTER(\n        ALLSELECTED(${cref(p.fld.f)}),\n        ISONORAFTER(${cref(p.fld.f)}, MAX(${cref(p.fld.f)}), ${p.dir ? "ASC" : "DESC"})\n    )\n)` }) },
      { name: tr("Total de la categoría (filtros aplicados)"), params: [BASE, CAT], gen: (p) => ({ name: `Total de ${fname(p.base.f)} para ${fname(p.cat.f)}`, expr: `CALCULATE(\n    ${vx(p.base)},\n    ALLSELECTED(${cref(p.cat.f)})\n)` }) },
      { name: tr("Total de la categoría (filtros no aplicados)"), params: [BASE, CAT], // DAX no medido
        gen: (p) => ({ name: `Total de ${fname(p.base.f)} para ${fname(p.cat.f)} (sin filtros)`, expr: `CALCULATE(\n    ${vx(p.base)},\n    ALL(${cref(p.cat.f)})\n)` }) },
    ]],
    [tr("Operaciones matemáticas"), [
      { name: "Suma", params: [BASE, { id: "b", label: tr("Valor que se agregará"), type: "value" }], gen: (p) => ({ name: `${fname(p.base.f)} más ${fname(p.b.f)}`, expr: `${vx(p.base)} + ${vx(p.b)}` }) },
      { name: "Resta", params: [BASE, { id: "b", label: tr("Valor que se restará"), type: "value" }], gen: (p) => ({ name: `${fname(p.base.f)} menos ${fname(p.b.f)}`, expr: `${vx(p.base)} - ${vx(p.b)}` }) },
      { name: tr("Multiplicación"), params: [BASE, { id: "b", label: tr("Valor por el que se multiplicará"), type: "value" }], gen: (p) => ({ name: `${fname(p.base.f)} x ${fname(p.b.f)}`, expr: `${vx(p.base)} * ${vx(p.b)}` }) },
      { name: tr("División"), params: [{ id: "base", label: tr("Numerador"), type: "value" }, { id: "b", label: tr("Denominador"), type: "value" }], gen: (p) => ({ name: `${fname(p.base.f)} dividido por ${fname(p.b.f)}`, expr: `DIVIDE(\n    ${vx(p.base)},\n    ${vx(p.b)}\n)` }) },
      { name: "Diferencia porcentual", desc: tr("Permite calcular la diferencia porcentual entre dos valores."), params: [BASE, { id: "cmp", label: tr("Valores que se van a comparar"), type: "value" }, BLANKS],
        gen: (p) => ({ name: `% de diferencia entre ${fname(p.cmp.f)} y ${fname(p.base.f)}`, // medido hasta la línea 8; la rama «no generar espacios» no se midió
          expr: `VAR __BASELINE_VALUE = ${vx(p.base)}\nVAR __VALUE_TO_COMPARE = ${vx(p.cmp)}\nRETURN\n` + (p.blank ? ind("DIVIDE(__VALUE_TO_COMPARE - __BASELINE_VALUE, __BASELINE_VALUE)") : ind("IF(\n    NOT ISBLANK(__VALUE_TO_COMPARE),\n    DIVIDE(__VALUE_TO_COMPARE - __BASELINE_VALUE, __BASELINE_VALUE)\n)")) }) },
      { name: tr("Coeficiente de correlación"), params: [CAT, { id: "x", label: tr("Medida X"), type: "value" }, { id: "y", label: tr("Medida Y"), type: "value" }], // DAX no medido
        gen: (p) => ({ name: `Correlación de ${fname(p.x.f)} y ${fname(p.y.f)} por ${fname(p.cat.f)}`, expr: `VAR __T =\n    ADDCOLUMNS(\n        KEEPFILTERS(VALUES(${cref(p.cat.f)})),\n        "@x", CALCULATE(${vx(p.x)}),\n        "@y", CALCULATE(${vx(p.y)})\n    )\nVAR __N = COUNTROWS(__T)\nVAR __SX = SUMX(__T, [@x])\nVAR __SY = SUMX(__T, [@y])\nVAR __SXY = SUMX(__T, [@x] * [@y])\nVAR __SX2 = SUMX(__T, [@x] * [@x])\nVAR __SY2 = SUMX(__T, [@y] * [@y])\nRETURN\n    DIVIDE(\n        __N * __SXY - __SX * __SY,\n        SQRT((__N * __SX2 - __SX * __SX) * (__N * __SY2 - __SY * __SY))\n    )` }) },
    ]],
    ["Texto", [
      { name: tr("Clasificación por estrellas"), params: [BASE, { id: "stars", label: tr("Número de estrellas"), type: "num", def: 5 }, { id: "lo", label: tr("Valor de la clasificación más baja"), type: "num", def: 0 }, { id: "hi", label: tr("Valor de la clasificación más alta"), type: "num", def: 1 }], // DAX no medido
        gen: (p) => { const n = Math.max(1, Math.round(+p.stars || 5)); return { name: `Clasificación por estrellas de ${fname(p.base.f)}`, expr: `VAR __VALUE = ${vx(p.base)}\nVAR __LOWEST = ${+p.lo || 0}\nVAR __HIGHEST = ${+p.hi || 0}\nVAR __STARS = ${n}\nVAR __RATING = ROUND(DIVIDE(__VALUE - __LOWEST, __HIGHEST - __LOWEST) * __STARS, 0)\nVAR __CLAMPED = MAX(0, MIN(__STARS, __RATING))\nRETURN\n    IF(\n        ISBLANK(__VALUE),\n        BLANK(),\n        REPT("★", __CLAMPED) & REPT("☆", __STARS - __CLAMPED)\n    )` }; } },
      { name: tr("Lista concatenada de valores"), params: [{ id: "fld", label: tr("Campo"), type: "any" }, { id: "max", label: tr("Número de valores antes del truncamiento"), type: "num", def: 5 }],
        gen: (p) => { const c = cref(p.fld.f); return { name: `Lista de valores de ${fname(p.fld.f)}`, // medido hasta CONCATENATEX(TOPN(...; el resto (", etc.") no se midió
          expr: `VAR __DISTINCT_VALUES_COUNT = DISTINCTCOUNT(${c})\nVAR __MAX_VALUES_TO_SHOW = ${Math.max(1, Math.round(+p.max || 5))}\nRETURN\n    IF(\n        __DISTINCT_VALUES_COUNT > __MAX_VALUES_TO_SHOW,\n        CONCATENATE(\n            CONCATENATEX(\n                TOPN(__MAX_VALUES_TO_SHOW, VALUES(${c}), ${c}),\n                ${c},\n                ", "\n            ),\n            ", etc."\n        ),\n        CONCATENATEX(VALUES(${c}), ${c}, ", ")\n    )` }; } },
    ]],
  ];
  const ALLCALCS = CALCS.flatMap(([, l]) => l);
  // el orden de Desktop: Agregado por categoría, Filtros, Inteligencia de tiempo, Totales, Operaciones matemáticas, Texto

  let st = null, host = null, popEl = null;
  const fresh = () => ({ calc: null, z: {}, nums: {}, sels: {}, touched: {}, table: null, listOpen: false, copilot: true });
  const closePop = () => { if (popEl) popEl.remove(); popEl = null; };

  const accepts = (type, f) => {
    if (type === "value") return f.kind === "measure" || f.type === "number";
    if (type === "date") return f.kind === "column" && f.type === "date";
    if (type === "field") return f.kind === "column" && f.type !== "bool";
    return f.kind === "column"; // cat / any / filter
  };
  const zoneError = (par, z) => {
    if (!z) return st.touched[par.id] ? tr("Este parámetro es obligatorio.") : "";
    if (par.type === "date" && !isMainDate(z.f)) return DATE_ERR;
    if (par.type === "filter" && z.val == null) return st.touched[par.id + "v"] ? tr("Este parámetro es obligatorio.") : "";
    return "";
  };
  const valid = () => !!st.calc && st.calc.params.every((par) => {
    if (["sel", "num"].includes(par.type)) return true;
    const z = st.z[par.id];
    return z && !(par.type === "date" && !isMainDate(z.f)) && (par.type !== "filter" || z.val != null);
  });

  async function distinct(f) {
    try {
      const r = await api("GET", `/api/table?limit=1000&name=${encodeURIComponent(f.table)}`), k = r.columns.indexOf(f.column);
      return [...new Set(r.rows.map((x) => x[k]).filter((v) => v !== null && v !== ""))].slice(0, 200);
    } catch { return []; }
  }
  const lit = (v, type) => (type === "number" ? String(v) : type === "bool" ? (String(v).toLowerCase() === "true" ? "TRUE()" : "FALSE()") : type === "date" ? `DATEVALUE("${v}")` : '"' + String(v).replace(/"/g, '""') + '"');

  async function setZone(par, f) {
    if (!accepts(par.type, f)) return;
    const z = { f, agg: f.kind === "column" && par.type === "value" ? defAgg(f) : null };
    if (par.type === "filter") { z.vals = await distinct(f); z.val = null; z.lit = null; }
    st.z[par.id] = z; st.touched[par.id] = true; render();
  }

  function popup(anchor, items) {
    closePop();
    const r = anchor.getBoundingClientRect();
    popEl = h("div", { class: "qm-pop", role: "menu", style: `left:${Math.max(4, Math.min(r.left, innerWidth - 250))}px;top:${Math.min(r.bottom + 2, innerHeight - 260)}px` }, items);
    document.body.append(popEl);
  }
  function pickField(par, anchor) {
    const items = [];
    if (par.type === "value" && S.model.measures.length) items.push(h("div", { class: "qm-ph" }, tr("Medidas")), ...S.model.measures.map((m) => h("button", { role: "menuitem", onclick: () => { closePop(); setZone(par, { kind: "measure", name: m.name }); } }, m.name)));
    for (const t of S.model.tables) {
      const cols = t.columns.filter((c) => accepts(par.type, { kind: "column", type: c.type }));
      if (cols.length) items.push(h("div", { class: "qm-ph" }, t.name), ...cols.map((c) => h("button", { role: "menuitem", "data-f": t.name + "[" + c.name + "]", onclick: () => { closePop(); setZone(par, { kind: "column", table: t.name, column: c.name, type: c.type }); } }, c.name)));
    }
    popup(anchor, items.length ? items : [h("div", { class: "qm-ph" }, tr("No hay campos disponibles"))]);
  }
  function zoneEl(par) {
    const z = st.z[par.id], err = zoneError(par, z);
    const box = h("div", { class: "qm-zone" + (z ? " has" : ""), "data-p": par.id });
    box.addEventListener("dragover", (e) => { e.preventDefault(); box.classList.add("over"); });
    box.addEventListener("dragleave", () => box.classList.remove("over"));
    box.addEventListener("drop", (e) => { e.preventDefault(); box.classList.remove("over"); let f; try { f = JSON.parse(e.dataTransfer.getData("text/plain")); } catch { return; } if (f && accepts(par.type, f)) setZone(par, f); else { st.touched[par.id] = true; render(); } });
    if (!z) box.append(h("button", { class: "qm-add", "aria-label": par.label + ": agregar datos", onclick: (e) => pickField(par, e.currentTarget) }, tr("Agregar datos")));
    else {
      box.append(h("span", { class: "qm-fname", title: fname(z.f) }, fname(z.f)),
        h("button", { class: "qm-x", "aria-label": tr("Quitar ") + fname(z.f), title: tr("Quitar"), onclick: () => { delete st.z[par.id]; st.touched[par.id] = true; render(); } }, "✕"),
        h("button", { class: "qm-opt", "aria-label": tr("Opciones de datos"), title: tr("Opciones de datos"), onclick: (e) => {
          const a = e.currentTarget;
          const its = [h("button", { role: "menuitem", onclick: () => { closePop(); pickField(par, a); } }, tr("Cambiar campo…"))];
          if (z.agg) its.push(h("div", { class: "qm-ph" }, tr("Agregación")), ...AGGS.map(([k, t]) => h("button", { role: "menuitem", "data-agg": k, onclick: () => { closePop(); z.agg = k; render(); } }, (z.agg === k ? "✓ " : "") + t)));
          popup(a, its);
        } }, ">"));
    }
    const out = [h("div", { class: "qm-lab" }, par.label), box];
    if (err) out.push(h("div", { class: "qm-err" + (err === DATE_ERR ? " red" : ""), role: "alert" }, err === DATE_ERR ? h("span", { class: "qm-ei" }, "✕") : null, err));
    if (par.type === "filter" && z) {
      const sel = h("select", { class: "qm-sel", "data-p": par.id + "v", "aria-label": tr("Seleccione un valor"), onchange: (e) => { const v = z.vals[e.target.selectedIndex - 1]; z.val = v === undefined ? null : v; z.lit = v === undefined ? null : lit(v, z.f.type); st.touched[par.id + "v"] = true; render(); } },
        h("option", { value: "" }, tr("Seleccione un valor")), ...z.vals.map((v, i) => h("option", { value: i, selected: z.val === v }, String(v))));
      out.push(sel);
      const e2 = zoneError(par, z); if (e2) out.push(h("div", { class: "qm-err" }, e2));
    }
    return out;
  }
  function paramEl(par) {
    if (par.type === "num") return [h("div", { class: "qm-lab" }, par.label), h("input", { class: "qm-num", type: "number", "data-p": par.id, "aria-label": par.label, value: st.nums[par.id] ?? par.def, oninput: (e) => { st.nums[par.id] = e.target.value; } })];
    if (par.type === "sel") return [h("div", { class: "qm-lab" }, par.label), h("select", { class: "qm-sel", "data-p": par.id, "aria-label": par.label, onchange: (e) => { st.sels[par.id] = e.target.selectedIndex; } }, par.opts.map((o, i) => h("option", { value: i, selected: (st.sels[par.id] ?? par.def ?? 0) === i }, o)))];
    return zoneEl(par);
  }

  function collect() {
    const p = {};
    for (const par of st.calc.params) {
      if (par.type === "num") p[par.id] = st.nums[par.id] ?? par.def;
      else if (par.type === "sel") p[par.id] = st.sels[par.id] ?? par.def ?? 0;
      else p[par.id] = st.z[par.id];
    }
    return p;
  }
  function preview() { try { return st.calc && valid() ? st.calc.gen(collect()) : null; } catch { return null; } }

  async function add() {
    if (!valid()) return;
    const g = preview(); if (!g) return;
    const names = new Set(S.model.measures.map((m) => m.name));
    let name = g.name, i = 1; while (names.has(name)) name = g.name + " " + ++i;
    const home = st.table && S.model.tables.some((t) => t.name === st.table) ? st.table : S.model.tables[0]?.name;
    try {
      S.model = await api("POST", "/api/measures", { name, home, expression: g.expr });
      renderAll();
      if (typeof editMeasure === "function") editMeasure(name); // la deja en la barra de fórmulas, editable
      toast(tr("Medida «") + name + tr("» creada"));
      st.calc = null; st.z = {}; st.nums = {}; st.sels = {}; st.touched = {}; render();
    } catch (e) { toast(e.message, true); }
  }

  function render() {
    if (!host) return;
    closePop();
    const body = host.querySelector(".qm-body");
    const parts = [];
    if (st.copilot) parts.push(h("div", { class: "qm-copilot" }, h("div", {}, h("b", {}, tr("AI Chat puede ayudar")), tr(" Obtenga sugerencias de medida en el panel AI Chat. "), h("a", { href: "#", id: "qm-try", onclick: (e) => { e.preventDefault(); ACT.copilot(); } }, tr("Probar ahora"))), h("button", { class: "qm-cx", "aria-label": tr("Cerrar aviso"), onclick: () => { st.copilot = false; render(); } }, "✕")));
    parts.push(h("p", { class: "qm-hint" }, tr("Seleccione un cálculo para crear una medida.")));
    const dd = h("button", { class: "qm-dd" + (st.listOpen ? " open" : ""), id: "qm-calc", "aria-haspopup": "listbox", "aria-expanded": String(st.listOpen), onclick: () => { st.listOpen = !st.listOpen; render(); } }, h("span", {}, st.calc ? st.calc.name : tr("Seleccionar un cálculo")), h("span", { class: "qm-car" }, "⌄"));
    parts.push(dd);
    if (st.listOpen) parts.push(h("div", { class: "qm-list", role: "listbox" }, CALCS.flatMap(([cat, list]) => [h("div", { class: "qm-cat" }, cat), ...list.map((c) => h("button", { role: "option", class: "qm-it", "data-calc": c.name, onclick: () => { st.calc = c; st.z = {}; st.nums = {}; st.sels = {}; st.touched = {}; st.listOpen = false; render(); } }, c.name))])));
    if (st.calc) {
      parts.push(h("div", { class: "qm-desc" }, st.calc.desc ? st.calc.desc + " " : "", h("a", { href: "https://learn.microsoft.com/power-bi/transform-model/desktop-quick-measures", target: "_blank", rel: "noopener" }, tr("Más información"))));
      for (const par of st.calc.params) parts.push(...paramEl(par));
    }
    body.replaceChildren(...parts);
    const b = host.querySelector("#qm-go"); if (b) b.disabled = !valid();
  }

  function mount() {
    if (host) return host;
    host = h("aside", { class: "rpane", id: "pane-qm", "data-title": "Medida rápida", hidden: true },
      h("div", { class: "pbody" },
        h("div", { class: "phead" }, h("h2", {}, tr("Medida rápida")), h("button", { class: "chev", id: "qm-close", "aria-label": tr("Cerrar Medida rápida"), title: tr("Cerrar Medida rápida"), onclick: () => close() }, ico("dblR", 14))),
        h("div", { class: "qm-body" }),
        h("div", { class: "qm-foot" }, h("button", { id: "qm-go", class: "qm-go", disabled: true, onclick: add }, "Agregar"))));
    return host;
  }
  function place() { // a la izquierda de Visualizaciones en el informe; antes de Datos en las demás vistas
    const viz = $("#pane-viz");
    if (S.view === "report" && viz && viz.parentNode) viz.parentNode.insertBefore(host, viz);
    else { const d = $("#pane-data"); d.parentNode.insertBefore(host, d); }
  }
  function open(table) {
    mount(); if (!st) st = fresh();
    const cur = S.view === "data" ? S.dataTable : S.mdlSel;
    st.table = table || cur || st.table || S.model.tables[0]?.name;
    host.hidden = false; place(); render(); if (typeof applyZoom === "function") applyZoom();
  }
  function close() { if (host) host.hidden = true; closePop(); st = null; if (typeof applyZoom === "function") applyZoom(); }

  const css = document.createElement("style");
  css.textContent = `#pane-qm{width:270px;background:#f5f5f5}#pane-qm[hidden]{display:none}#pane-qm .pbody{overflow:auto}.qm-body{padding:0 12px;flex:1}.qm-foot{padding:10px 12px;display:flex;justify-content:flex-end}
.qm-copilot{display:flex;gap:6px;background:var(--panel);padding:8px;margin:4px 0 8px;font-size:12px;border-bottom:1px solid var(--line)}.qm-copilot a{color:light-dark(#0f6cbd,var(--info-ink))}.qm-cx,.qm-x,.qm-opt{border:0;background:none;padding:2px 6px;cursor:pointer}
.qm-hint{margin:8px 0;font-size:12px}.qm-dd{width:100%;display:flex;justify-content:space-between;align-items:center;border:1px solid var(--line2);border-bottom:2px solid var(--line2);background:var(--panel);padding:8px;font-size:14px;text-align:left}.qm-dd.open{border-bottom-color:var(--accent)}
.qm-list{background:var(--panel);box-shadow:0 4px 14px rgba(0,0,0,.25);max-height:340px;overflow:auto;margin-bottom:6px}.qm-cat{font-weight:600;padding:8px 12px 4px;font-size:13px}.qm-it{display:block;width:100%;text-align:left;border:0;background:none;padding:6px 12px 6px 28px;font-size:13px}.qm-it:hover,.qm-pop button:hover{background:var(--hover)}
.qm-desc{font-size:12px;margin:6px 0 14px}.qm-desc a{color:var(--accent)}.qm-lab{font-size:15px;margin:10px 0 4px}
.qm-zone{display:flex;align-items:center;border:1px dashed #555;padding:3px;min-height:30px;background:transparent}.qm-zone.over{background:light-dark(#e6f2ff,var(--sel))}.qm-zone.has{background:var(--panel);border-style:solid;border-color:var(--line2)}.qm-fname{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding:0 6px;font-size:13px}.qm-add{flex:1;border:0;background:none;text-align:left;color:light-dark(#555,var(--muted));font-size:13px;padding:4px 6px}
.qm-sel,.qm-num{width:100%;border:1px solid var(--line2);background:var(--panel);padding:7px;font-size:13px;margin-top:2px}.qm-err{color:light-dark(#a4262c,var(--error-ink));font-size:12px;margin-top:4px}.qm-err.red{display:flex;gap:6px}.qm-ei{flex:none;width:14px;height:14px;border-radius:50%;background:#d13438;color:#fff;font-size:9px;text-align:center;line-height:14px}
.qm-go{background:var(--accent);color:var(--accent-ink);border:0;padding:8px 18px;font-weight:600;font-size:14px}.qm-go:disabled{background:none;color:light-dark(#a19f9d,var(--muted))}.qm-pop{position:fixed;z-index:9999;background:var(--panel);box-shadow:0 4px 14px rgba(0,0,0,.3);min-width:200px;max-height:300px;overflow:auto;padding:4px 0}.qm-pop button{display:block;width:100%;text-align:left;border:0;background:none;padding:5px 14px;font-size:13px}.qm-ph{font-weight:600;font-size:12px;padding:6px 12px 2px;color:light-dark(#555,var(--muted))}`;
  document.head.append(css);
  document.addEventListener("click", (e) => { if (popEl && !popEl.contains(e.target) && !e.target.closest(".qm-add,.qm-opt")) closePop(); });
  document.addEventListener("binam:view", () => { if (host && !host.hidden) place(); });
  ACT.qm = () => open();
  return { open, close, CALCS: ALLCALCS, get state() { return st; } };
})();
