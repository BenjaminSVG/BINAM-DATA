"use strict";
/* Binam Data DAX: editor (highlight, autocomplete, signature help, squiggles, formatter), formula bar and the DAX query view. */

const DAX_KW = new Set("DEFINE EVALUATE ORDER BY START AT VAR RETURN MEASURE COLUMN TABLE ASC DESC TRUE FALSE IN".split(" "));

/* signature: [parameters, description] */
const DAX_SIG = {
  SUM: ["column", tr("Suma todos los números de una columna.")], AVERAGE: ["column", tr("Media aritmética de una columna.")], MIN: ["column | scalar1, scalar2", tr("Valor mínimo de una columna o de dos valores.")], MAX: ["column | scalar1, scalar2", tr("Valor máximo de una columna o de dos valores.")],
  COUNT: ["column", tr("Cuenta las celdas numéricas de una columna.")], COUNTA: ["column", tr("Cuenta las celdas no vacías.")], COUNTROWS: ["table", tr("Número de filas de una tabla.")], DISTINCTCOUNT: ["column", tr("Número de valores distintos.")], COUNTBLANK: ["column", tr("Cuenta las celdas vacías.")],
  SUMX: ["table, expression", tr("Suma una expresión evaluada fila a fila.")], AVERAGEX: ["table, expression", tr("Media de una expresión evaluada fila a fila.")], MAXX: ["table, expression", tr("Máximo de una expresión por fila.")], MINX: ["table, expression", tr("Mínimo de una expresión por fila.")], COUNTX: ["table, expression", tr("Cuenta valores no vacíos de una expresión por fila.")],
  CALCULATE: ["expression, [filter1], [filter2], …", tr("Evalúa una expresión en un contexto de filtro modificado.")], CALCULATETABLE: ["table, [filter1], …", tr("Evalúa una tabla en un contexto de filtro modificado.")],
  FILTER: ["table, filterExpression", tr("Filas de la tabla que cumplen la condición.")], ALL: ["tableOrColumn, [column2], …", tr("Quita filtros de una tabla o columnas.")], ALLEXCEPT: ["table, column1, [column2], …", tr("Quita todos los filtros salvo los de las columnas indicadas.")], ALLSELECTED: ["[tableOrColumn]", tr("Quita filtros de contexto manteniendo los externos.")], REMOVEFILTERS: ["[tableOrColumn], …", tr("Quita filtros (solo dentro de CALCULATE).")], KEEPFILTERS: ["expression", tr("Añade el filtro sin reemplazar los existentes.")],
  VALUES: ["tableOrColumn", tr("Valores distintos de una columna en el contexto actual.")], DISTINCT: ["tableOrColumn", tr("Valores distintos de una columna.")], SELECTEDVALUE: ["column, [alternateResult]", tr("Valor único seleccionado o el alternativo.")], HASONEVALUE: ["column", tr("TRUE si el contexto tiene un solo valor.")], ISBLANK: ["value", tr("TRUE si el valor está en blanco.")], ISFILTERED: ["tableOrColumn", tr("TRUE si la columna está filtrada directamente.")], ISINSCOPE: ["column", tr("TRUE si la columna es un nivel de agrupación.")],
  RELATED: ["column", tr("Valor de una columna en la tabla del lado «uno».")], RELATEDTABLE: ["table", tr("Filas relacionadas del lado «varios».")], USERELATIONSHIP: ["column1, column2", tr("Activa una relación inactiva en CALCULATE.")], CROSSFILTER: ["column1, column2, direction", tr("Cambia la dirección del filtro cruzado.")], TREATAS: ["table, column1, [column2], …", tr("Aplica una tabla como filtro a otras columnas.")],
  ADDCOLUMNS: ["table, name, expression, …", tr("Añade columnas calculadas a una tabla.")], SELECTCOLUMNS: ["table, name, expression, …", tr("Devuelve columnas calculadas.")], SUMMARIZE: ["table, groupBy_column, …, [name, expression]", tr("Resume una tabla agrupando por columnas.")], SUMMARIZECOLUMNS: ["groupBy_column, …, [filterTable], …, name, expression, …", tr("Agrupa y calcula medidas (como un visual).")], GROUPBY: ["table, groupBy_column, …, [name, expression]", tr("Agrupa con iteradores sobre CURRENTGROUP.")],
  TOPN: ["n, table, orderBy_expression, [order], …", tr("Las N primeras filas por una expresión.")], GENERATESERIES: ["start, end, [increment]", tr("Tabla de una columna con una serie numérica.")], CALENDAR: ["startDate, endDate", tr("Tabla de fechas contiguas.")], CALENDARAUTO: ["[fiscalYearEndMonth]", tr("Calendario según las fechas del modelo.")], DATATABLE: ["name, type, …, data", tr("Tabla literal.")], ROW: ["name, expression, …", tr("Tabla de una fila.")], UNION: ["table1, table2, …", tr("Unión de tablas.")], INTERSECT: ["table1, table2", tr("Filas comunes.")], EXCEPT: ["table1, table2", tr("Filas de la primera ausentes en la segunda.")], CROSSJOIN: ["table1, table2, …", tr("Producto cartesiano.")], GENERATE: ["table1, table2", tr("Producto cruzado con tabla evaluada por fila.")], NATURALINNERJOIN: ["left, right", tr("Combinación interna natural.")], LOOKUPVALUE: ["result_column, search_column, search_value, …", tr("Busca un valor por coincidencia.")],
  IF: ["logical_test, value_if_true, [value_if_false]", tr("Devuelve un valor según una condición.")], SWITCH: ["expression, value, result, …, [else]", tr("Evalúa una expresión frente a una lista de valores.")], IFERROR: ["value, value_if_error", tr("Valor alternativo si hay error.")], COALESCE: ["expression, expression, …", tr("Primer valor que no está en blanco.")], DIVIDE: ["numerator, denominator, [alternateResult]", tr("División segura (blanco si divide por 0).")], AND: ["logical1, logical2", tr("Y lógico.")], OR: ["logical1, logical2", tr("O lógico.")], NOT: ["logical", tr("Negación lógica.")], BLANK: ["", tr("Devuelve un blanco.")],
  DATE: ["year, month, day", tr("Fecha a partir de año, mes y día.")], YEAR: ["date", tr("Año de una fecha.")], MONTH: ["date", tr("Mes de una fecha.")], DAY: ["date", tr("Día de una fecha.")], TODAY: ["", tr("Fecha actual.")], NOW: ["", tr("Fecha y hora actuales.")], DATEADD: ["dates, number_of_intervals, interval", tr("Desplaza fechas por intervalos.")], DATEDIFF: ["start, end, interval", tr("Diferencia entre dos fechas.")], EOMONTH: ["start_date, months", tr("Último día del mes.")], EDATE: ["start_date, months", tr("Fecha desplazada n meses.")], SAMEPERIODLASTYEAR: ["dates", tr("Mismo periodo del año anterior.")], DATESYTD: ["dates, [year_end_date]", tr("Fechas del año hasta hoy.")], DATESMTD: ["dates", tr("Fechas del mes hasta hoy.")], DATESINPERIOD: ["dates, start_date, number_of_intervals, interval", tr("Fechas de un periodo.")], DATESBETWEEN: ["dates, start_date, end_date", tr("Fechas entre dos fechas.")], TOTALYTD: ["expression, dates, [filter], [year_end_date]", tr("Acumulado anual.")], TOTALMTD: ["expression, dates, [filter]", tr("Acumulado mensual.")], PARALLELPERIOD: ["dates, number_of_intervals, interval", tr("Periodo paralelo.")], PREVIOUSMONTH: ["dates", tr("Mes anterior.")], PREVIOUSYEAR: ["dates", tr("Año anterior.")], FIRSTDATE: ["dates", tr("Primera fecha.")], LASTDATE: ["dates", tr("Última fecha.")],
  FORMAT: ["value, format_string", tr("Convierte un valor a texto con formato.")], CONCATENATE: ["text1, text2", tr("Une dos textos.")], CONCATENATEX: ["table, expression, [delimiter], [orderBy], …", tr("Concatena una expresión por fila.")], LEFT: ["text, [num_chars]", tr("Caracteres iniciales.")], RIGHT: ["text, [num_chars]", tr("Caracteres finales.")], MID: ["text, start, num_chars", tr("Subcadena.")], LEN: ["text", tr("Longitud de un texto.")], UPPER: ["text", tr("A mayúsculas.")], LOWER: ["text", tr("A minúsculas.")], TRIM: ["text", tr("Quita espacios sobrantes.")], SUBSTITUTE: ["text, old_text, new_text, [instance]", tr("Reemplaza texto.")], SEARCH: ["find, within, [start], [notFound]", tr("Posición de un texto (sin distinguir mayúsculas).")], FIND: ["find, within, [start], [notFound]", tr("Posición de un texto.")], CONTAINSSTRING: ["within, find", tr("TRUE si el texto contiene la cadena.")],
  ROUND: ["number, num_digits", tr("Redondea.")], ROUNDUP: ["number, num_digits", tr("Redondea hacia arriba.")], ROUNDDOWN: ["number, num_digits", tr("Redondea hacia abajo.")], INT: ["number", tr("Parte entera.")], ABS: ["number", tr("Valor absoluto.")], POWER: ["number, power", tr("Potencia.")], SQRT: ["number", tr("Raíz cuadrada.")], MOD: ["number, divisor", tr("Resto.")], FLOOR: ["number, significance", tr("Redondea hacia abajo al múltiplo.")], CEILING: ["number, significance", tr("Redondea hacia arriba al múltiplo.")],
  RANKX: ["table, expression, [value], [order], [ties]", tr("Posición de un valor en una tabla.")], WINDOW: ["from, from_type, to, to_type, [relation], [orderBy], [blanks], [partitionBy]", tr("Ventana de filas de una partición.")], OFFSET: ["delta, [relation], [orderBy], …", tr("Fila desplazada.")], INDEX: ["position, [relation], [orderBy], …", tr("Fila por posición.")], ORDERBY: ["expression, [order], …", tr("Orden para funciones de ventana.")], PARTITIONBY: ["column, …", tr("Particiones para funciones de ventana.")], MOVINGAVERAGE: ["expression, window, …", tr("Media móvil.")], RUNNINGSUM: ["expression, …", tr("Suma acumulada.")], EARLIER: ["column, [number]", tr("Valor de un contexto de fila anterior.")],
};

for (const l of DAX_MORE.split("\n")) { const [n, ps, d] = l.split("|"); DAX_SIG[n] = [ps, d]; }
for (const n of DAX_INFO) DAX_SIG["INFO." + n] = ["[restriction_name, restriction_value], …", tr("Metadatos del modelo: {0}.", n.toLowerCase())];
const DAX_FN = Object.keys(DAX_SIG).sort(), DAX_FNSET = new Set(DAX_FN);
const daxParams = (fn) => DAX_SIG[fn][0].split(/,\s*(?![^\[]*\])/).filter(Boolean);
/* option words an argument accepts: function -> { argument index: words } */
const DAX_OPT = (() => {
  const iv = "DAY MONTH QUARTER YEAR", dt = "INTEGER DOUBLE STRING BOOLEAN CURRENCY DATETIME VARIANT", ax = "ROWS COLUMNS", rs = "HIGHESTPARENT LOWESTPARENT NONE", rel = "ABS REL", ty = "TEXT INTEGER", o = "ASC DESC";
  const T = { DATEADD: { 2: iv }, DATEDIFF: { 2: "SECOND MINUTE HOUR DAY WEEK MONTH QUARTER YEAR" }, DATESINPERIOD: { 3: iv }, PARALLELPERIOD: { 2: iv }, CONVERT: { 1: dt }, EXTERNALMEASURE: { 1: dt }, CROSSFILTER: { 2: "BOTH ONEWAY ONEWAY_LEFTFILTERSRIGHT ONEWAY_RIGHTFILTERSLEFT NONE" }, RANKX: { 3: o, 4: "DENSE SKIP" }, "RANK.EQ": { 2: o }, RANK: { 0: "DENSE SKIP" },
    WINDOW: { 1: rel, 3: rel }, PATHITEM: { 2: ty }, PATHITEMREVERSE: { 2: ty }, RUNNINGSUM: { 1: ax, 2: ax, 4: rs }, MOVINGAVERAGE: { 2: ax, 3: ax, 4: ax, 6: rs }, FIRST: { 1: ax, 4: rs }, LAST: { 1: ax, 4: rs }, PREVIOUS: { 1: ax, 2: ax, 5: rs }, NEXT: { 1: ax, 2: ax, 5: rs }, RANGE: { 2: ax }, COLLAPSE: { 1: ax }, COLLAPSEALL: { 1: ax }, EXPAND: { 1: ax }, EXPANDALL: { 1: ax } };
  return (fn, i) => {
    if (fn === "DATATABLE") return i % 2 ? dt.split(" ") : [];
    if (/^(TOPN|TOPNSKIP|SAMPLE|ORDERBY|CONCATENATEX|ISAFTER|ISONORAFTER|SUBSTITUTEWITHINDEX)$/.test(fn) && i > 0) return o.split(" ");
    return (T[fn] && T[fn][i] || "").split(" ").filter(Boolean);
  };
})();

/* ---------- tokenizer / highlighter ---------- */
const DX_ID = /[A-Za-z_À-￿]/, DX_IDC = /[\w.À-￿]/;
function daxTok(src) {
  const out = [], n = src.length;
  let i = 0;
  const push = (t, s, open = false) => out.push({ t, s, e: i, v: src.slice(s, i), open }); /* open: comment, text or name without its closing mark */
  while (i < n) {
    const c = src[i], s = i;
    if (/\s/.test(c)) { while (i < n && /\s/.test(src[i])) i++; push("ws", s); continue; }
    if ((c === "/" && src[i + 1] === "/") || (c === "-" && src[i + 1] === "-")) { while (i < n && src[i] !== "\n") i++; push("cm", s, true); continue; }
    if (c === "/" && src[i + 1] === "*") { const k = src.indexOf("*/", i + 2); i = k < 0 ? n : k + 2; push("cm", s, k < 0); continue; }
    if (c === '"' || c === "'") {
      let open = true; i++;
      while (i < n) { if (src[i] === c) { if (src[i + 1] === c) { i += 2; continue; } i++; open = false; break; } i++; }
      push(c === '"' ? "str" : "tbl", s, open); continue;
    }
    if (c === "[") { let open = true; i++; while (i < n) { if (src[i] === "]") { if (src[i + 1] === "]") { i += 2; continue; } i++; open = false; break; } i++; } push("col", s, open); continue; }
    if (/[0-9]/.test(c) || (c === "." && /[0-9]/.test(src[i + 1] || ""))) { const m = /^\d*\.?\d+(?:[eE][+-]?\d+)?/.exec(src.slice(i)); i += m ? m[0].length : 1; push("num", s); continue; }
    if (DX_ID.test(c)) {
      while (i < n && DX_IDC.test(src[i])) i++;
      let j = i; while (j < n && /\s/.test(src[j])) j++;
      const w = src.slice(s, i).toUpperCase();
      push(src[j] === "(" ? "fn" : src[i] === "[" ? "tbl" : DAX_KW.has(w) ? "kw" : "id", s); continue;
    }
    i++;
    if (["<=", ">=", "<>", "==", "&&", "||"].includes(src.slice(s, s + 2))) i++;
    push("op", s);
  }
  return out;
}
const dxEsc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
function daxHtml(src, err) {
  let html = "";
  for (const t of daxTok(src)) {
    const cls = t.t === "ws" || t.t === "op" || t.t === "id" ? "" : "dx-" + t.t;
    const bad = err && t.s < err[1] && t.e > err[0];
    if (!bad) { html += cls ? `<span class="${cls}">${dxEsc(t.v)}</span>` : dxEsc(t.v); continue; }
    const a = Math.max(err[0], t.s) - t.s, b = Math.min(err[1], t.e) - t.s;
    const part = (x, k) => (x ? `<span class="${(cls + (k ? " dx-err" : "")).trim()}">${dxEsc(x)}</span>` : "");
    html += part(t.v.slice(0, a), 0) + part(t.v.slice(a, b), 1) + part(t.v.slice(b), 0);
  }
  return html + "\n";
}

/* map a parser / engine message to a [start, end) range in the source */
function daxErrRange(src, msg) {
  const sig = daxTok(src).filter((t) => t.t !== "ws" && t.t !== "cm");
  const last = sig[sig.length - 1];
  const tk = (k) => { const t = sig[Math.min(Math.max(k, 0), sig.length - 1)]; return t ? [t.s, t.e] : [0, src.length]; };
  let m;
  if ((m = /(?:at token|from) (\d+)/.exec(msg))) return tk(+m[1]);
  if ((m = /unexpected character '?"?(.)/.exec(msg))) { const k = src.indexOf(m[1]); if (k >= 0) return [k, k + 1]; }
  const open = [];
  for (const t of sig) { if (t.v === "(") open.push(t); else if (t.v === ")" && !open.pop()) return [t.s, t.e]; }
  if (/unexpected end|expected|unterminated/.test(msg)) return open.length && !/unterminated/.test(msg) ? [open[0].s, open[0].e] : last ? [last.s, last.e] : [0, src.length];
  const names = [...msg.matchAll(/(?:column|table|measure|función|function)\s+'?([^\s'\]]+(?:\[[^\]]*\])?)/gi)].map((x) => x[1]);
  for (const nm of names) { const k = src.toLowerCase().indexOf(nm.toLowerCase()); if (k >= 0) return [k, k + nm.length]; }
  return last ? [last.s, last.e] : [0, src.length];
}

/* ---------- formatter (DAX Formatter style: UPPERCASE functions, "FN ( args )", one argument per line when long) ---------- */
function daxFormat(src) {
  const toks = daxTok(src).filter((t) => t.t !== "ws");
  const MAXW = 60, pad = (n) => " ".repeat(n), up = (t) => (t.v || "").toUpperCase();
  let pos = 0;
  // tree: arrays of items; item = token | { call, args } | { paren } | { brace }
  function seq(stop) {
    const items = [];
    while (pos < toks.length && !stop(toks[pos])) {
      const t = toks[pos++];
      if (t.t === "fn" && toks[pos] && toks[pos].v === "(") { pos++; items.push({ call: t.v.toUpperCase(), args: args(")") }); }
      else if (t.v === "(") items.push({ paren: args(")") });
      else if (t.v === "{") items.push({ brace: args("}") });
      else items.push(t);
    }
    return items;
  }
  function args(close) {
    const out = [];
    for (;;) {
      out.push(seq((t) => t.v === "," || t.v === close));
      const t = toks[pos++];
      if (!t || t.v === close) return out;
    }
  }
  const isGroup = (x) => x.call !== undefined || x.paren || x.brace;
  const kids = (x) => x.args || x.paren || x.brace;
  const hasLC = (items) => items.some((x) => (x.t === "cm" && !x.v.startsWith("/*")) || (isGroup(x) && kids(x).some(hasLC)));
  const bare = /^(true|false|asc|desc|in|var|return)$/i;
  function group(x, ind, inl) {
    const [o, c] = x.call !== undefined ? [x.call + " (", ")"] : x.paren ? ["(", ")"] : ["{", "}"];
    const a = kids(x);
    const one = a.length === 1 && !a[0].length ? o + " " + c : o + " " + a.map((g) => flow(g, 0, true)).join(", ") + " " + c;
    if (inl || (one.length <= MAXW && !a.some(hasLC))) return one;
    return o + "\n" + a.map((g, k) => pad(ind + 4) + flow(g, ind + 4, false) + (k < a.length - 1 ? "," : "")).join("\n") + "\n" + pad(ind) + c;
  }
  function flow(items, ind, inl) {
    let s = "", glue = false, prev = null;
    for (const x of items) {
      if (x.t === "cm") {
        s += (s && !glue ? " " : "") + x.v;
        if (!x.v.startsWith("/*")) { s += "\n" + pad(ind); glue = true; } else glue = false;
        prev = x; continue;
      }
      const p = isGroup(x) ? group(x, ind, inl) : x.t === "kw" && bare.test(x.v) ? x.v.toUpperCase() : x.v;
      if (!s) { s = p; glue = x.t === "op" && /^[-+]$/.test(x.v); }
      else if (x.v === ",") { s += ", "; glue = true; }
      else if (x.t === "op") {
        if (prev && prev.t !== "op" && prev.t !== "cm") { s += " " + p + " "; glue = true; } // binary
        else { s += (glue ? "" : " ") + p; glue = true; } // unary
      } else {
        s += (glue || (prev && prev.t === "tbl" && x.t === "col") ? "" : " ") + p; glue = false;
      }
      prev = x;
    }
    return s.replace(/[ \t]+$/, "");
  }
  // VAR ... RETURN
  function expr(items, ind) {
    if (!(items.length && items[0].t === "kw" && up(items[0]) === "VAR")) return flow(items, ind, false);
    let out = "", rest = items;
    while (rest.length && rest[0].t === "kw" && up(rest[0]) === "VAR") {
      const eq = rest.findIndex((x) => x.v === "="), ret = rest.findIndex((x, k) => k > 0 && x.t === "kw" && (up(x) === "VAR" || up(x) === "RETURN"));
      out += pad(ind) + "VAR " + rest.slice(1, eq).map((x) => x.v).join("") + " =\n" + pad(ind + 4) + flow(rest.slice(eq + 1, ret < 0 ? rest.length : ret), ind + 4, false) + "\n";
      rest = ret < 0 ? [] : rest.slice(ret);
    }
    if (rest.length) out += pad(ind) + "RETURN\n" + pad(ind + 4) + flow(rest.slice(1), ind + 4, false);
    return out.trimStart().replace(/\n$/, "");
  }
  const all = seq(() => false);
  const head = ["DEFINE", "EVALUATE", "ORDER", "START"], isHead = (x) => x.t === "kw" && head.includes(up(x));
  if (!all.some(isHead)) return expr(all, 0);
  const parts = [];
  for (const x of all) { if (isHead(x)) parts.push([up(x), []]); else if (!parts.length) parts.push(["", [x]]); else parts[parts.length - 1][1].push(x); }
  const out = [];
  for (const [k, it] of parts) {
    if (k === "DEFINE") {
      out.push("DEFINE");
      const defs = [];
      for (const x of it) {
        const d = defs[defs.length - 1], w = x.t === "kw" ? up(x) : "";
        if (["MEASURE", "COLUMN", "TABLE"].includes(w) || (w === "VAR" && (!d || d.k === "VAR"))) defs.push({ k: w, items: [] });
        else if (d) d.items.push(x);
      }
      for (const d of defs) {
        const eq = d.items.findIndex((x) => x.v === "=");
        out.push(pad(4) + d.k + " " + d.items.slice(0, eq).map((x) => x.v).join("") + " =\n" + pad(8) + expr(d.items.slice(eq + 1), 8));
      }
    } else if (k === "EVALUATE") out.push("EVALUATE\n" + expr(it, 0));
    else if (k === "ORDER") out.push("ORDER BY\n" + pad(4) + flow(it[0] && up(it[0]) === "BY" ? it.slice(1) : it, 4, false));
    else if (k === "START") out.push("START AT\n" + pad(4) + flow(it[0] && up(it[0]) === "AT" ? it.slice(1) : it, 4, false));
    else out.push(flow(it, 0, false));
  }
  return out.join("\n");
}

/* ---------- suggestions: what DAX offers at a caret (the popup itself is in suggest.js) ---------- */
const DAX_NAMES = /^(ADDCOLUMNS|SELECTCOLUMNS|SUMMARIZE|SUMMARIZECOLUMNS|GROUPBY|ROW|ROLLUPADDISSUBTOTAL)$/; /* functions that name new columns with a text */
/* o: { kind: "expr"|"query", model(): {tables, measures}, home(): table of the row context, words: extra keywords } */
function daxCalls(sig) { /* open brackets at the end of a token list, innermost last: { fn, a: argument index } */
  const st = [];
  sig.forEach((t, i) => {
    if (t.v === "(" || t.v === "{") st.push({ fn: t.v === "(" && i && /^[A-Za-z]/.test(sig[i - 1].v) && sig[i - 1].t !== "tbl" ? sig[i - 1].v.toUpperCase() : null, a: 0 });
    else if (t.v === ")" || t.v === "}") st.pop();
    else if (t.v === "," && st.length) st[st.length - 1].a++;
  });
  return st;
}
function daxContext(v, p, force, o) {
  const M = o.model(), home = o.home ? o.home() : null, toks = daxTok(v), cur = toks.find((t) => t.s < p && p <= t.e);
  const inside = !!cur && (p < cur.e || cur.open), word = !!cur && /^(id|fn|kw|tbl)$/.test(cur.t) && v[cur.s] !== "'";
  if (cur && ((inside && /^(cm|str)$/.test(cur.t)) || cur.t === "num")) return null;
  const held = word || (inside && /^(col|tbl)$/.test(cur.t)), end = held ? cur.s : p;
  const sig = toks.filter((t) => t.e <= end && t.t !== "ws" && t.t !== "cm"), last = sig[sig.length - 1], up = last ? last.v.toUpperCase() : "";
  if (held && up === "VAR" && word) return null; /* naming a new variable */
  const eq = (a, b) => a.toLowerCase() === b.toLowerCase(), table = (n) => M.tables.find((t) => eq(t.name, n));
  const unq = (t) => (t.v[0] === "'" ? t.v.slice(1, t.open ? undefined : -1).replace(/''/g, "'") : t.v);
  const br = (c) => "[" + c.replace(/]/g, "]]") + "]", ref = (t, c) => DaxEd.quote(t) + br(c);
  /* the closing mark after the caret belongs to the name being edited unless something else comes before it */
  const closeAt = (known) => { if (cur.open) return p; const whole = v.slice(cur.s + 1, cur.e - 1), rest = v.slice(p, cur.e - 1); return known(whole) || /^[^\[\](){},'"=\n]*$/.test(rest) ? cur.e : p; };
  /* names the expression itself defines */
  const localCols = () => {
    const out = [], all = toks.filter((t) => t.t !== "ws" && t.t !== "cm");
    all.forEach((t, i) => {
      if (t.s >= end && t.e >= p && held && t === cur) return;
      if (t.t === "str" && !t.open && all[i + 1] && all[i + 1].v === "," && i) { const c = daxCalls(all.slice(0, i)).pop(); if (c && DAX_NAMES.test(c.fn)) out.push(t.v.slice(1, -1).replace(/""/g, '"')); }
      if (t.t === "col" && !t.open && i > 1 && /^(MEASURE|COLUMN)$/i.test(all[i - 2].v)) out.push(t.v.slice(1, -1).replace(/]]/g, "]"));
    });
    return [...new Set(out)];
  };
  const meas = (x) => ({ l: x.name, k: "meas", d: x.home ? "Medida · " + x.home : x.d || "Medida", ins: br(x.name) });

  if (inside && cur.t === "col") {
    const q = v.slice(cur.s + 1, p), pv = toks[toks.indexOf(cur) - 1], T = pv && pv.e === cur.s && /^(tbl|id|kw|fn)$/.test(pv.t) ? pv : null, tb = T && table(unq(T));
    const to = closeAt((n) => M.measures.some((x) => eq(x.name, n)) || M.tables.some((t) => t.columns.some((c) => eq(c.name, n))));
    const col = (t, c, bare) => ({ l: c.name, k: "col", d: t.name, ins: bare ? br(c.name) : ref(t.name, c.name), from: bare || !T ? cur.s : T.s });
    const items = tb ? [...tb.columns.map((c) => col(tb, c, true)), ...M.measures.filter((x) => x.home && eq(x.home, tb.name)).map(meas)]
      : [...M.measures.map(meas), ...localCols().map((n) => ({ l: n, k: "col", d: tr("Columna de la expresión"), ins: br(n) })), ...[...M.tables].sort((a, b) => (b.name === home) - (a.name === home)).flatMap((t) => t.columns.map((c) => col(t, c, t.name === home)))];
    return { from: cur.s, items: AC.rank(items, q).map((it) => ({ ...it, to })) };
  }
  if (inside && cur.t === "tbl" && !word) {
    const to = closeAt((n) => !!table(n));
    return { from: cur.s, items: AC.rank(M.tables.map((t) => ({ l: t.name, k: "tbl", d: "Tabla", ins: "'" + t.name.replace(/'/g, "''") + "'", to })), v.slice(cur.s + 1, p)) };
  }

  const q = word ? v.slice(cur.s, p) : "", from = word ? cur.s : p;
  if (!word && cur && cur.t === "tbl" && force && table(unq(cur))) return { from: p, items: table(unq(cur)).columns.map((c) => ({ l: c.name, k: "col", d: unq(cur), ins: br(c.name) })) };
  /* names with spaces: "Dim Pro" is the start of 'Dim Producto' although it is two words */
  const phrases = [];
  for (let i = toks.length - 1, n = 0; i >= 0 && n < 9; i--) {
    const t = toks[i];
    if (t.s >= p) continue;
    if (/^(str|col|cm)$/.test(t.t) || t.v[0] === "'" || /[(),{}=\n]/.test(t.v)) break;
    n++; if (t.t !== "ws" && t.s < from) phrases.unshift([t.s, AC.fold(v.slice(t.s, p))]);
  }
  const starts = !last || (last.t === "op" && !/^[)}]$/.test(last.v)) || /^(RETURN|IN|EVALUATE|DEFINE|BY|AT|MEASURE|COLUMN|TABLE)$/.test(up);
  const call = daxCalls(sig).pop(), fn = call && DAX_SIG[call.fn] ? call.fn : null;
  let prm = "";
  if (fn) { const ps = daxParams(fn), rep = ps.findIndex((x) => x.includes("…")); prm = ps[call.a] && (rep < 0 || call.a < rep) ? ps[call.a] : rep > 0 ? ps[rep - 1] : ""; }
  const wantT = /table|left|right/i.test(prm) || /^(EVALUATE|IN|MEASURE|COLUMN|TABLE)$/.test(up), wantC = /column|dates/i.test(prm) && !/^table$/i.test(prm);

  const kw = (k) => ({ l: k, k: "kw", d: tr("Palabra clave"), ins: k + (/^(ASC|DESC|TRUE|FALSE)$/.test(k) ? "" : " "), more: true });
  const opts = (fn ? DAX_OPT(fn, call.a) : []).map((k) => ({ l: k, k: "kw", d: tr("Opción de {0}", fn), ins: k }));
  const vars = [...new Set(toks.filter((t) => t.t !== "ws" && t.t !== "cm").flatMap((t, i, a) => (i && a[i - 1].v.toUpperCase() === "VAR" && /^(id|fn|kw)$/.test(t.t) && t.e <= from ? [t.v] : [])))].map((n) => ({ l: n, k: "var", d: "Variable", ins: n }));
  const fns = DAX_FN.filter((f) => f !== "TRUE" && f !== "FALSE").map((f) => ({ l: f, k: "fn", d: DAX_SIG[f][1], tip: f + "(" + DAX_SIG[f][0] + ")\n" + DAX_SIG[f][1], ins: f, call: true }));
  const tabs = M.tables.map((t) => ({ l: t.name, k: "tbl", d: "Tabla", ins: DaxEd.quote(t.name) })), ms = M.measures.map(meas);
  const cols = M.tables.flatMap((t) => t.columns.map((c) => ({ l: t.name + "[" + c.name + "]", m: [c.name, t.name + "[" + c.name + "]"], k: "col", d: "Columna", ins: ref(t.name, c.name) })));
  const loc = localCols().map((n) => ({ l: n, k: "col", d: tr("Columna de la expresión"), ins: br(n) }));
  const kws = [...(o.words || []), ...(o.kind === "query" ? ["DEFINE", "EVALUATE", "MEASURE", "COLUMN", "TABLE", "ORDER BY", "START AT"] : []), "VAR", "RETURN", "IN", "TRUE", "FALSE", "ASC", "DESC"].map(kw);
  const data = wantT ? [tabs, cols, ms] : wantC ? [cols, tabs, ms] : [ms, cols, tabs];
  let all = [...opts, ...vars, ...(up === "DEFINE" || !last ? kws : []), ...(q && !wantT && !wantC ? [fns, ms, loc, tabs, cols] : [...data, loc, fns]).flat(), ...(up === "DEFINE" || !last ? [] : kws)];
  /* a name with spaces started further back */
  const far = [];
  if (phrases.length) for (const it of all) if (/[^A-Za-z0-9_.]/.test(it.l)) { const n = AC.fold((it.m || [it.l])[0]), h_ = phrases.find(([, f]) => n.startsWith(f)); if (h_) far.push({ ...it, from: h_[0], sc: 0 }); }
  if (!q && !force && !starts) return far.length ? { from, items: far, soft: true } : null;
  if (!q && !force && !v.trim()) return null;
  if (!q && !force && far.length) return { from, items: far, soft: true };
  if (far.length) { const s = new Set(far.map((x) => x.l + x.k)); all = [...far, ...all.filter((x) => !s.has(x.l + x.k))]; }
  const whole = word ? AC.fold(cur.v) : "";
  /* where a table or a column is expected they go before anything else that matches, even a function with that exact name */
  const want = (it) => (it.k === (wantT ? "tbl" : "col") && (it.m || [it.l]).some((n) => AC.fold(n).startsWith(AC.fold(q))) ? 0 : 1);
  let ranked = AC.rank(all, q);
  if (q && (wantT || wantC)) ranked = [...ranked.filter((x) => !want(x)), ...ranked.filter(want)];
  const items = ranked.map((it) => {
    const to = word && p < cur.e && (it.m || [it.l]).some((n) => AC.fold(n).startsWith(whole)) ? cur.e : p;
    return it.call ? { ...it, to, ins: it.l + (/^\s*\(/.test(v.slice(to)) ? "" : "("), more: true } : { ...it, to };
  });
  return { from, items, soft: !q };
}
function daxSignature(v, p) {
  const st = daxCalls(daxTok(v.slice(0, p)).filter((t) => t.t !== "ws" && t.t !== "cm")).filter((c) => DAX_SIG[c.fn]), top = st[st.length - 1];
  if (!top) return null;
  const params = daxParams(top.fn), rep = params.findIndex((x) => x.includes("…")), act = rep >= 0 && top.a >= rep ? rep : top.a;
  return [h("div", { class: "dx-sg" }, top.fn + "(", ...params.flatMap((x, i) => [i ? ", " : "", h("span", { class: i === act ? "cur" : "" }, x)]), ")"), h("div", { class: "dx-sd" }, DAX_SIG[top.fn][1])];
}

/* ---------- editor ---------- */
const DaxEd = {
  quote: (t) => (/^[A-Za-z_]\w*$/.test(t) && !DAX_FNSET.has(t.toUpperCase()) && !DAX_KW.has(t.toUpperCase()) ? t : "'" + t.replace(/'/g, "''") + "'"),
  /* suggestions and signature help on any textarea that takes DAX */
  suggest(ta, o = {}) {
    const q = { kind: "expr", model: () => (typeof S !== "undefined" && S.model) || { tables: [], measures: [] }, ...o };
    return AC.attach(ta, { context: (v, p, force) => daxContext(v, p, force, q), signature: daxSignature, host: o.host });
  },
  /* decorate a textarea: returns { el, ta, setError, refresh, check, format, comment } */
  build(ta, o = {}) {
    const kind = o.kind || "expr";
    const wrap = h("div", { class: "dx" + (o.gutter ? " gut" : "") + (o.class ? " " + o.class : "") });
    const code = h("code"), hl = h("pre", { class: "dx-hl", "aria-hidden": "true" }, code), gut = o.gutter ? h("pre", { class: "dx-gut", "aria-hidden": "true" }) : null;
    const msg = h("div", { class: "dx-msg", hidden: true });
    ta.classList.add("dx-ta"); ta.setAttribute("spellcheck", "false"); ta.setAttribute("wrap", "off");
    wrap.append(...[gut, hl, ta, msg].filter(Boolean));
    let err = null, seq = 0, timer;
    const sync = () => { code.style.transform = `translate(${-ta.scrollLeft}px,${-ta.scrollTop}px)`; if (gut) gut.style.transform = `translateY(${-ta.scrollTop}px)`; };
    function refresh() {
      code.innerHTML = daxHtml(ta.value, err);
      if (gut) gut.textContent = ta.value.split("\n").map((_, i) => i + 1).join("\n");
      sync();
      msg.hidden = !(err && err[2]) || !!o.onMsg; msg.textContent = err ? err[2] || "" : "";
      if (o.onMsg) o.onMsg(err ? err[2] || "" : "");
      wrap.classList.toggle("has-err", !!(err && err[2]));
    }
    /* the engine has the last word: a syntax check still on its way must not wipe its error */
    function setError(text, detail = text) { clearTimeout(timer); seq++; err = text ? [...daxErrRange(ta.value, detail), text] : null; refresh(); }
    async function check() {
      const mine = ++seq, input = ta.value, src = o.expression?.(input) ?? input;
      const offset = input.length - src.length;
      if (!src.trim()) { err = null; refresh(); return; }
      let r;
      try { r = await api("POST", "/api/dax/check", { query: src, kind }); } catch { return; }
      if (mine !== seq) return;
      if (!r.ok) err = [...daxErrRange(src, r.engineError || r.error).map(n => n + offset), r.error];
      else {
        const bad = daxTok(src).find((t) => t.t === "fn" && !DAX_FNSET.has(t.v.toUpperCase()) && !/^(INFO|ISO|IF)\./i.test(t.v) && !/^(MEASURE|COLUMN|TABLE|VAR|RETURN|DEFINE|EVALUATE|ASC|DESC|IN)$/i.test(t.v));
        err = bad ? [bad.s + offset, bad.e + offset, tr("La función {0} no está disponible en el motor DAX de Binam Data", bad.v.toUpperCase())] : null;
      }
      refresh();
    }
    function onInput() { refresh(); clearTimeout(timer); timer = setTimeout(check, 350); o.onChange && o.onChange(ta.value); }
    ta.addEventListener("input", onInput);
    ta.addEventListener("scroll", sync);
    const sg = DaxEd.suggest(ta, { kind, home: o.home, host: wrap });
    ta.addEventListener("keydown", (e) => {
      if (e.key === "Tab" && !e.ctrlKey) { e.preventDefault(); AC.replace(ta, ta.selectionStart, ta.selectionEnd, "    "); sg.hide(); }
      if (e.key.toLowerCase() === "f" && e.shiftKey && e.altKey) { e.preventDefault(); ed.format(); }
      if (e.key === "/" && e.ctrlKey) { e.preventDefault(); ed.comment(); }
      o.onKey && o.onKey(e);
    });
    const ed = {
      el: wrap, ta, refresh, setError, check,
      format() { const f = daxFormat(ta.value); if (f !== ta.value) { AC.replace(ta, 0, ta.value.length, f); sg.hide(); } },
      comment(un) {
        const v = ta.value, a = v.lastIndexOf("\n", ta.selectionStart - 1) + 1; let e = v.indexOf("\n", ta.selectionEnd); if (e < 0) e = v.length;
        const lines = v.slice(a, e).split("\n"), all = lines.every((l) => /^\s*\/\//.test(l));
        const t = lines.map((l) => (un || all ? l.replace(/^(\s*)\/\/ ?/, "$1") : "// " + l)).join("\n");
        AC.replace(ta, a, e, t); ta.setSelectionRange(a, a + t.length); sg.hide();
      },
    };
    new ResizeObserver(refresh).observe(wrap);
    setTimeout(refresh, 0);
    return ed;
  },
};

/* ---------- formula bar (new measure / column / table, edit a measure) ---------- */
const FB = { cur: null };
function fbClose() { $("main").classList.remove("fb"); const b = $("#formulabar"); if (b) { b.hidden = true; b.replaceChildren(); } FB.cur = null; }
function fbOpen(spec) { // spec: { kind: "measure"|"column"|"table", name, table, expr, isNew }
  const bar = $("#formulabar"); if (!bar) return;
  FB.cur = spec;
  const nm = h("input", { id: "fb-name", class: "fb-name", value: spec.name, "aria-label": tr("Nombre"), spellcheck: false });
  const ta = h("textarea", { id: "fb-expr", "aria-label": tr("Fórmula DAX"), rows: 1 }); ta.value = spec.expr || "";
  const assignment = (s) => {
    const match = /^\s*([\p{L}_][\p{L}\p{M}\p{N}_ .]*?)\s*=(?![=])\s*(\S[\s\S]*)$/u.exec(s);
    return match && !/^(?:(?:VAR|RETURN|DEFINE|EVALUATE)\b|(?:TRUE|FALSE)$)/i.test(match[1]) ? match : null;
  };
  const grow = () => { ed.el.style.height = Math.min(12, ta.value.split("\n").length) * 20 + 8 + "px"; const m = $("main"); m.classList.add("fb"); m.style.setProperty("--fbh", $("#formulabar").offsetHeight + "px"); };
  const ed = DaxEd.build(ta, { kind: "expr", class: "fb-ed", expression: spec.isNew ? (s) => assignment(s)?.[2] : undefined, home: () => (spec.kind === "column" && tsel ? tsel.value : null), onChange: grow, onMsg: (t) => { const m = $("#fb-msg"); if (m) { m.textContent = t; m.title = t; } } });
  FB.ed = ed;
  const tsel = spec.kind === "table" ? null : h("select", { id: "fb-home", "aria-label": spec.kind === "column" ? tr("Tabla de la columna") : tr("Tabla principal") }, S.model.tables.map((t) => h("option", { value: t.name, selected: t.name === spec.table }, t.name)));
  const msg = h("span", { class: "fb-msg", id: "fb-msg" });
  const save = async () => {
    const match = spec.isNew && assignment(ta.value);
    const name = (match ? match[1] : nm.value).trim(), expression = match ? match[2] : ta.value;
    if (!name) { msg.textContent = tr("Escribe un nombre."); return; }
    try {
      // como Desktop, una medida con referencias rotas se guarda y la barra queda abierta con el error
      const broken = spec.kind === "measure" && await measureError(tsel.value, expression);
      if (spec.kind === "measure") {
        if (!spec.isNew && spec.name !== name) await renameMeasure(spec.name, name);
        S.model = await api("POST", "/api/measures", { name, home: tsel.value, expression });
      } else if (spec.kind === "column") {
        S.model = await api("POST", "/api/calc/column", { table: tsel.value, name, expression });
        if (typeof MDL !== "undefined") MDL.setMeta("cols", tsel.value + "[" + name + "]", { expr: expression });
      } else {
        S.model = await api("POST", "/api/calc/table", { name, expression });
        if (typeof MDL !== "undefined") MDL.setMeta("tables", name, { expr: expression });
      }
      if (!broken) fbClose();
      renderAll(); toast({ measure: "Medida guardada", column: "Columna calculada creada", table: "Tabla calculada creada" }[spec.kind]);
      if (!broken) return;
      Object.assign(spec, { name, table: tsel.value, isNew: false });
      nm.value = name; ta.value = expression; msg.textContent = msg.title = broken.text; ed.setError(broken.text, broken.detail); grow();
    } catch (e) { msg.textContent = e.message; ed.setError(e.message, e.engineError); }
  };
  bar.replaceChildren(h("div", { class: "fb-row" },
    h("button", { class: "fb-b", id: "fb-cancel", title: tr("Cancelar (Esc)"), "aria-label": tr("Cancelar"), onclick: fbClose }, ico("xmark", 13)),
    h("button", { class: "fb-b ok", id: "fb-ok", title: tr("Confirmar (Ctrl+Intro)"), "aria-label": tr("Confirmar"), onclick: save }, ico("chk", 13)),
    h("span", { class: "fb-kind" }, { measure: "Medida", column: "Columna", table: "Tabla" }[spec.kind]), nm, h("span", { class: "fb-eq" }, "="), ed.el, tsel, msg));
  bar.hidden = false; grow();
  const splitFormula = (s) => {
    const match = assignment(s);
    if (!match) return false;
    nm.value = match[1].trim();
    ta.value = match[2];
    ta.dispatchEvent(new Event("input", { bubbles: true }));
    ta.focus();
    return true;
  };
  nm.addEventListener("paste", e => { if (splitFormula(e.clipboardData.getData("text"))) e.preventDefault(); });
  // en la expresión, solo si lo pegado la sustituye entera
  ta.addEventListener("paste", e => { if (ta.selectionEnd - ta.selectionStart === ta.value.length && splitFormula(e.clipboardData.getData("text"))) e.preventDefault(); });
  nm.addEventListener("input", () => {
    const at = nm.value.indexOf("=");
    if (at < 0) return;
    if (!ta.value.trim()) return void splitFormula(nm.value);
    nm.value = nm.value.slice(0, at).trim(); // con fórmula escrita, «=» solo pasa a ella
    ta.focus();
  });
  for (const input of [nm, ta]) input.addEventListener("keydown", e => {
    if (e.defaultPrevented || e.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); save(); }
    if (e.key === "Escape") fbClose();
  });
  if (spec.isNew) { nm.focus(); nm.select(); } else ta.focus();
  ed.check();
}
function newCalc(kind) {
  const names = { measure: S.model.measures.map((m) => m.name), column: [], table: S.model.tables.map((t) => t.name) }[kind];
  const base = tr({ measure: "Medida", column: "Columna", table: "Tabla" }[kind]);
  let i = 1, nm = base; while (names.includes(nm)) nm = base + " " + ++i;
  const cur = S.view === "data" ? S.dataTable : S.mdlSel || S.fieldSel;
  fbOpen({ kind, name: nm, table: S.model.tables.find((t) => t.name === cur)?.name || S.model.tables[0]?.name || "", expr: "", isNew: true });
}
/* el servidor reescribe modelo, cálculos y metadatos; el informe de la ventana (y su historial de deshacer) se reescribe aquí */
async function renameMeasure(from, to) {
  S.model = await api("POST", "/api/measures/rename", { from, to });
  const is = (n) => typeof n === "string" && n.toLowerCase() === from.toLowerCase();
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    if (o.type === "measure" && is(o.name)) o.name = to;
    if (o.by && is(o.by.name)) o.by.name = to;
    Object.values(o).forEach(walk);
  };
  walk(S.report);
  M5.rewrite(walk);
  saveReport();
}
/* ---------- columnas y «Eliminar del modelo» ---------- */
/* paso de Power Query para que «Actualizar» conserve el cambio; null si la columna es calculada o la tabla no sale de una consulta */
function columnStep(table, column, base, make) {
  const q = (S.model.queries || []).find((x) => x.name.toLowerCase() === table.toLowerCase());
  if (!q || q.storage || isParam(q.m) || tableOf(table)?.columns.find((c) => c.name === column)?.calc) return null;
  return (m) => {
    const p = wrapped({ m }), name = uniqName(tr(base), p.steps.map((s) => s.name));
    return buildLet([...p.steps, { name, expr: make(p.result) }], mId(name));
  };
}
/* el editor de Power Query guarda su copia de las consultas: si tiene cambios sin aplicar, se conserva y solo se le añade el paso */
function syncQueries(table, step) {
  if (!PQ.dirty) return loadFromModel(true);
  const q = step && PQ.list.find((x) => x.name.toLowerCase() === table.toLowerCase());
  if (q) q.m = step(q.m);
}
const colFixed = (table) => { const t = tableOf(table); return !t || !!t.calc || (S.model.calcgroups || []).some((g) => g.table === table); };
async function renameColumn(table, from, to) {
  const step = columnStep(table, from, "Columnas con nombre cambiado", (p) => `Table.RenameColumns(${p}, {{${mStr(from)}, ${mStr(to)}}})`);
  const q = (S.model.queries || []).find((x) => x.name.toLowerCase() === table.toLowerCase());
  S.model = await api("POST", "/api/columns/rename", { table, from, to, m: step ? step(q.m) : undefined });
  const is = (a, b) => typeof a === "string" && a.toLowerCase() === b.toLowerCase();
  const auto = `LocalDateTable_${table}_`;
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    if (is(o.table, table) && is(o.column, from)) o.column = to;
    for (const [k, v] of Object.entries(o)) {
      if (v === auto + from) o[k] = auto + to;
      else walk(v);
    }
  };
  walk(S.report);
  S.report.hiddenFields = (S.report.hiddenFields || []).map((k) => (is(k, `${table}.${from}`) ? `${table}.${to}` : k));
  M5.rewrite(walk);
  S.cross = null;
  syncQueries(table, step);
  saveReport(); renderAll();
}
async function deleteColumn(table, column) {
  const step = columnStep(table, column, "Columnas quitadas", (p) => `Table.RemoveColumns(${p}, {${mStr(column)}})`);
  const q = (S.model.queries || []).find((x) => x.name.toLowerCase() === table.toLowerCase());
  const body = { table, column, m: step ? step(q.m) : undefined };
  const run = async (url, payload, s) => { S.model = await api("POST", url, payload); syncQueries(table, s); renderAll(); };
  await run("/api/columns/delete", body, step);
  window.pushModelUndo(() => run("/api/undo_delete", undefined, null), () => run("/api/columns/delete", body, step));
}
/* diálogo de «Cambiar nombre» de una columna o medida */
/* medidas de un bloque DEFINE que no están igual en el modelo: [{name, home, expression}] */
function daxDefineChanges(text) {
  // comentarios y cadenas se tapan con la misma longitud para buscar las palabras clave sin engaños
  const clean = text.replace(/(\/\/|--)[^\n]*|\/\*[\s\S]*?\*\//g, (s) => " ".repeat(s.length));
  const mask = clean.replace(/"(?:[^"]|"")*"/g, (s) => '"' + " ".repeat(s.length - 2) + '"');
  const end = /\b(?:MEASURE|EVALUATE)\b|^[ \t]*(?:COLUMN|TABLE|VAR(?=[^\n]*\bEVALUATE\b))\b/gim;
  const head = /\bMEASURE\s+('(?:[^']|'')*'|[\w.]+)\s*\[((?:[^\]]|\]\])+)\]\s*=/gi;
  const out = [], have = (S.model && S.model.measures) || [];
  for (let m; (m = head.exec(mask));) {
    end.lastIndex = head.lastIndex;
    const stop = end.exec(mask)?.index ?? mask.length;
    const home = m[1].replace(/^'|'$/g, "").replace(/''/g, "'"), name = clean.slice(m.index, head.lastIndex).match(/\[((?:[^\]]|\]\])+)\]/)[1].replace(/\]\]/g, "]");
    const expression = clean.slice(head.lastIndex, stop).trim(), old = have.find((x) => x.name === name);
    if (expression && (!old || old.expression.trim() !== expression || old.home !== home)) out.push({ name, home, expression });
  }
  return out;
}
async function askRename(f) {
  const old = f.kind === "measure" ? f.name : f.column;
  const r = await IX.ask(tr("Cambiar nombre"), [{ k: "n", label: tr("Nombre"), value: old }]);
  const to = r?.n.trim();
  if (!to || to === old) return;
  try {
    if (f.kind === "measure") { await renameMeasure(old, to); renderAll(); } else await renameColumn(f.table, old, to);
  } catch (e) { toast(e.message, true); }
}
// como Desktop (medido, notes/08): «Eliminar del modelo» pide confirmación
async function removeFromModel(name, run) {
  if (!(await confirmDlg(tr("Eliminar del modelo"), tr("¿Está seguro de que quiere eliminar «{0}»?", name), tr("Sí")))) return;
  try { await run(); } catch (e) { toast(e.message, true); }
}
/* menú del encabezado de una tabla: el servidor renombra modelo, DAX, consultas e informe */
async function renameTable(from, to) {
  if (PQ.dirty) return toast(tr("Aplica o descarta antes los cambios de Binam Queries."), true);
  await flushReport();
  S.model = await api("POST", "/api/tables/rename", { from, to });
  S.report = await api("GET", "/api/report");
  const low = from.toLowerCase();
  S.report.hiddenFields = (S.report.hiddenFields || []).map((k) => (k.toLowerCase().startsWith(low + ".") ? to + k.slice(from.length) : k));
  M5.rewrite((o) => { const w = (x) => { if (!x || typeof x !== "object") return; if (typeof x.table === "string" && x.table.toLowerCase() === low) x.table = to; Object.values(x).forEach(w); }; w(o); });
  if (S.dataTable === from) S.dataTable = to;
  S.cross = null;
  await loadFromModel(true);
  saveReport(); renderAll();
}
async function askRenameTable(table) {
  const r = await IX.ask(tr("Cambiar nombre"), [{ k: "n", label: tr("Nombre"), value: table }]);
  const to = r?.n.trim();
  if (!to || to === table) return;
  try { await renameTable(table, to); } catch (e) { toast(e.message, true); }
}
/* menú contextual de una columna en la vista de tabla y en la de modelo */
const columnItems = (table, column) => [
  { t: tr("Cambiar nombre"), dis: colFixed(table), fn: () => askRename({ kind: "column", table, column }) },
  { t: tr("Eliminar del modelo"), dis: colFixed(table), fn: () => removeFromModel(column, () => deleteColumn(table, column)) },
];
function editMeasure(name) { const m = S.model.measures.find((x) => x.name === name); if (m) fbOpen({ kind: "measure", name: m.name, table: m.home, expr: m.expression, isNew: false }); }

Object.assign(ACT, {
  newmeasure: () => newCalc("measure"), newcol: () => newCalc("column"), newtable: () => newCalc("table"),
  daxfmt: () => DAXV.cur() && DAXV.cur().format(), daxcm: () => DAXV.cur() && DAXV.cur().comment(false), daxuncm: () => DAXV.cur() && DAXV.cur().comment(true),
});

/* ---------- DAX query view ---------- */
const DAXV = { cur: () => null, load: async () => {}, flush: async () => {} };
document.addEventListener("DOMContentLoaded", () => {
  const main = $("main");
  if (main && !$("#formulabar")) main.prepend(h("div", { id: "formulabar", class: "formulabar", hidden: true }));
  // click on a measure in the Data pane = edit its formula (as in Desktop)
  $("#fieldtree").addEventListener("click", (e) => { const f = e.target.closest(".field.measure"); if (f && !e.target.closest(".add")) editMeasure($(".fname", f).textContent); });

  const view = $("#view-dax");
  if (!view) return;
  // las consultas pertenecen al documento (como en Desktop), no al navegador
  const blank = () => ({ tabs: [{ name: tr("Consulta {0}", 1), text: "" }], cur: 0 });
  // las escrituras van en cadena: `flush` espera la que esté en curso, repite la que falló y propaga el error a quien guarda
  let st = blank(), timer = null, pending = false, chain = Promise.resolve(), doc = 0;
  const send = () => {
    clearTimeout(timer); timer = null; pending = false;
    const body = JSON.stringify(st), mine = doc;
    return (chain = chain.catch(() => {}).then(() => (mine === doc ? api("PUT", "/api/dax/queries", body) : null)).catch((e) => { if (mine === doc) pending = true; throw e; }));
  };
  const later = () => { pending = true; clearTimeout(timer); timer = setTimeout(() => send().catch((e) => toast(e.message, true)), 300); };
  const persist = () => { if (typeof GDX !== "undefined") GDX.dirty.on = true; later(); };
  DAXV.flush = () => (pending ? send() : chain);
  DAXV.load = async () => { doc++; clearTimeout(timer); timer = null; pending = false; await chain.catch(() => {}); chain = Promise.resolve(); const j = await api("GET", "/api/dax/queries"); st = j && j.tabs && j.tabs.length ? j : blank(); show(); };
  const ta = h("textarea", { id: "dax-editor", "aria-label": tr("Consulta DAX") });
  const ed = DaxEd.build(ta, { kind: "query", gutter: true, class: "dax-ed", onChange: (v) => { st.tabs[st.cur].text = v; persist(); },
    onKey: (e) => { if (((e.ctrlKey || e.metaKey) && e.key === "Enter") || e.key === "F5") { e.preventDefault(); run(); } } });
  DAXV.cur = () => ed;
  const out = h("div", { class: "dax-out" });
  const empty = () => out.replaceChildren(h("div", { class: "empty" }, h("div", { class: "empty-ic" }), h("p", {}, tr("Los resultados de la consulta se mostrarán aquí"))));
  const status = h("span", { class: "muted", id: "dax-status" });
  let results = [], cur = 0;
  // medido con un modelo en-US (R83): «6/13/2025 12:00:00 AM»; se usa la cultura del modelo
  const dateText = (x) => { const d = new Date(x.length === 10 ? x + "T00:00:00" : x), c = S.model?.meta?.culture || "en-US"; if (isNaN(d)) return x; try { return d.toLocaleDateString(c) + " " + d.toLocaleTimeString(c); } catch { return d.toLocaleDateString("en-US") + " " + d.toLocaleTimeString("en-US"); } };
  const cellText = (t, x, k) => (x === null ? "" : typeof x === "string" && t.dates.includes(k) ? dateText(x) : String(x));
  const pick = h("select", { id: "dax-pick", "aria-label": tr("Resultado"), onchange: () => { cur = pick.selectedIndex; draw(); } });
  const copy = h("button", { id: "dax-copy", title: tr("Copiar el resultado con encabezados"), onclick: async () => {
    const t = results[cur], clean = (x) => x.replace(/[\t\r\n]+/g, " ");
    try { await navigator.clipboard.writeText([t.columns, ...t.rows.map((r) => r.map((x, k) => cellText(t, x, k)))].map((r) => r.map(clean).join("\t")).join("\r\n")); toast(t.total > t.rows.length ? tr("Copiadas las primeras {0} filas de {1}", nloc(t.rows.length), nloc(t.total)) : tr("Resultado copiado")); }
    catch { toast(tr("No se pudo copiar el resultado"), true); }
  } }, ico("copy", 14), tr("Copia"));
  const tools = h("span", { class: "dax-tools", hidden: true }, pick, copy);
  function draw() {
    const t = results[cur];
    tools.hidden = !t; if (!t) return;
    const num = (k) => t.dates.includes(k) || t.rows.some((r) => typeof r[k] === "number");
    out.replaceChildren(h("div", { class: "dax-res" },
      t.total > t.rows.length ? h("div", { class: "muted" }, tr("Se muestran {0} de {1} filas", nloc(t.rows.length), nloc(t.total))) : null,
      h("div", { class: "dax-scroll" }, h("table", { class: "grid dax-grid" }, h("thead", {}, h("tr", {}, h("th", { class: "rn", "aria-label": tr("Número de fila") }, ico("table", 14)), t.columns.map((c, k) => h("th", { class: num(k) ? "num" : "", title: c }, c)))),
        h("tbody", {}, t.rows.map((row, i) => h("tr", {}, h("td", { class: "rn" }, String(i + 1)), row.map((x, k) => h("td", { class: num(k) ? "num" : "" }, cellText(t, x, k))))))))));
  }
  const tabsEl = h("div", { class: "pg-wrap" });
  const stLeft = () => { if (S.view === "dax") $("#st-left").textContent = st.tabs.length === 1 ? tr("{0} consulta de {1}", st.tabs.length, st.tabs.length) : tr("{0} consultas de {1}", st.tabs.length, st.tabs.length); };

  async function run() {
    status.textContent = tr("Ejecutando…");
    const t0 = performance.now();
    try {
      const r = await api("POST", "/api/dax", { query: ta.value, limit: 1000 });
      ed.setError(null);
      status.textContent = tr("{0} resultado(s) en {1} ms", r.results.length, Math.round(performance.now() - t0));
      results = r.results; cur = 0;
      pick.replaceChildren(...results.map((_, k) => h("option", {}, tr("Resultado {0} de {1}", k + 1, results.length))));
      draw();
    } catch (e) {
      status.textContent = "Error"; results = []; draw();
      ed.setError(e.message, e.engineError);
      out.replaceChildren(h("div", { class: "err dax-err" }, e.message));
    }
  }
  function show() {
    ta.value = st.tabs[st.cur].text; ed.refresh(); ed.check();
    tabsEl.replaceChildren(...st.tabs.map((t, i) => h("button", { class: "pg" + (i === st.cur ? " on" : ""), title: tr("Doble clic para renombrar"),
      onclick: () => { st.tabs[st.cur].text = ta.value; st.cur = i; if (st.tabs.length > 1) later(); show(); },
      ondblclick: async () => { const nm = await DLG.prompt(tr("Nombre de la consulta"), t.name); if (nm) { t.name = nm; persist(); show(); } } }, t.name,
    i === st.cur && st.tabs.length > 1 ? h("span", { class: "pg-del", role: "button", title: tr("Cerrar consulta"), "aria-label": tr("Cerrar consulta"), onclick: (e) => { e.stopPropagation(); st.tabs.splice(i, 1); st.cur = Math.max(0, i - 1); persist(); show(); } }, ico("xmark", 11)) : null)));
    results = []; draw(); empty(); status.textContent = ""; stLeft(); syncUpd();
  }
  document.addEventListener("binam:view", stLeft);
  let hideBn = false; try { hideBn = localStorage.getItem("binam.dax.banner") === "0"; } catch { /* ignore */ }
  const banner = h("div", { class: "dax-info", hidden: hideBn }, ico("info", 16), h("span", {}, h("b", {}, tr("Las consultas DAX se guardarán en el modelo")), tr("  No serán visibles cuando se publiquen en un servicio de informes en la nube. "), h("a", { href: "https://learn.microsoft.com/es-es/power-bi/transform-model/dax-query-view", target: "_blank", rel: "noopener" }, tr("Más información"))),
    h("button", { class: "dax-x", "aria-label": tr("Cerrar"), title: tr("Cerrar"), onclick: () => { banner.hidden = true; try { localStorage.setItem("binam.dax.banner", "0"); } catch { /* ignore */ } } }, ico("xmark", 14)));
  const resChev = h("button", { class: "dax-collapse", "aria-label": tr("Contraer resultados"), title: tr("Contraer resultados"), onclick: () => { out.hidden = !out.hidden; } }, ico("caretUp", 18));
  // «Actualizar modelo con cambios»: las medidas de DEFINE nuevas o distintas de las del modelo
  const updBtn = h("button", { class: "dax-upd", onclick: async () => {
    try { for (const m of daxDefineChanges(ta.value)) S.model = await api("POST", "/api/measures", m); renderAll(); toast(tr("Modelo actualizado")); } catch (e) { toast(e.message, true); }
    syncUpd();
  } });
  const syncUpd = () => { const n = daxDefineChanges(ta.value).length; updBtn.disabled = !n; updBtn.title = n ? tr("Guardar en el modelo las medidas de DEFINE") : tr("El modelo no tiene cambios pendientes"); updBtn.replaceChildren(ico("upload", 14), tr("Actualizar modelo con cambios ({0})", n)); };
  ta.addEventListener("input", syncUpd); document.addEventListener("binam:view", () => S.model && syncUpd());
  view.append(h("div", { class: "dax-wrap" }, banner,
    h("div", { class: "dax-bar" }, h("button", { class: "run", id: "dax-run", onclick: run }, h("span", { class: "tri" }), tr("Ejecutar")),
      updBtn, status),
    ed.el, h("div", { class: "dax-res-h" }, h("b", {}, tr("Resultados")), tools, resChev), out,
    h("div", { class: "pagebar" }, tabsEl, h("button", { class: "pg-add", title: tr("Nueva consulta"), "aria-label": tr("Nueva consulta"), onclick: () => { st.tabs[st.cur].text = ta.value; let n = 1; while (st.tabs.some((t) => t.name === tr("Consulta {0}", n))) n++; st.tabs.push({ name: tr("Consulta {0}", n), text: "" }); st.cur = st.tabs.length - 1; persist(); show(); } }, ico("plus", 20)))));
  show();
});
