// Sugerencias en todos los editores de fórmulas (DAX y M), tecleando como un usuario: node ui_suggest.mjs <url> <outdir>
// SUGGEST_ONLY=dax|dax2|m (barra y consulta, resto de DAX, Power Query) limita la parte que se ejecuta. Deja en <outdir>/suggest-<parte>.json la matriz editor x caso.
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const only = process.env.SUGGEST_ONLY || "";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1500, height: 860 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
await ctx.grantPermissions(["clipboard-read", "clipboard-write"]);
const p = await ctx.newPage(); p.setDefaultTimeout(8000);
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
let pass = 0, fail = 0; const matrix = {}; let ed = "";
const check = (ok, id, extra = "") => { (matrix[id] ||= {})[ed] = !!ok; console.log((ok ? "PASS " : "FAIL ") + ed + ": " + id + (ok || !extra ? "" : " -> " + extra)); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const post = async (path, data) => { const r = await p.request.post(url + path, { data }); if (!r.ok()) throw new Error(path + ": " + (await r.text())); return r.json(); };
const key = (k) => p.keyboard.press(k), type = (t) => p.keyboard.type(t);
const tick = () => p.evaluate(() => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0))));

let SEL = "";
/* texto con | en el cursor; se escribe como entrada del usuario para conservar «deshacer» */
const put = async (t) => {
  const i = t.indexOf("|"), v = t.replace("|", "");
  await p.evaluate(([s, v, i]) => { const e = document.querySelector(s); e.focus(); e.select(); document.execCommand(v ? "insertText" : "delete", false, v); e.setSelectionRange(i, i); }, [SEL, v, i < 0 ? v.length : i]);
  await tick(); await p.evaluate((s) => document.querySelector(s).dispatchEvent(new MouseEvent("click", { bubbles: true })), SEL);
};
const state = async () => {
  await tick();
  return p.evaluate((s) => {
    const vis = (q) => [...document.querySelectorAll(q)].find((e) => e.offsetParent !== null || (e.getClientRects().length && !e.hidden)), e = document.querySelector(s) || document.createElement("textarea"), ac = vis(".dx-ac, .pq-ac"), sg = vis(".dx-sig, .pq-sigtip");
    const R = (x) => { const r = x.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom }; };
    const it = ac ? [...ac.querySelectorAll(".dx-it, .pq-aci")] : [];
    return { open: !!ac && it.length > 0, items: it.map((x) => x.querySelector(".dx-l, .l").textContent), sel: it.findIndex((x) => x.classList.contains("on")), help: it.map((x) => (x.querySelector(".dx-d, small") || {}).textContent || ""), box: ac && R(ac), sig: sg ? sg.textContent : "", sbox: sg && R(sg), v: e.value, c: e.selectionStart, ed: R(e), W: innerWidth, H: innerHeight };
  }, SEL);
};
const at = (s) => s.v.slice(0, s.c) + "|" + s.v.slice(s.c);
const offers = async (id, before, typed, want) => { await put(before); if (typed) await type(typed); const s = await state(); check(s.open && s.items.includes(want), id, `${at(s)} [${s.items.slice(0, 6)}]`); return s; };
const pick = async (want, k = "Enter") => { const s = await state(), i = s.items.indexOf(want); if (i < 0) return s; for (let j = Math.max(0, s.sel); j < i; j++) await key("ArrowDown"); if (s.sel < 0) await key("ArrowDown"); await key(k); return state(); };
const takes = async (id, before, typed, want, after, k) => { await put(before); await type(typed); const s = await pick(want, k); check(at(s) === after, id, at(s) + " esperado " + after); };
const silent = async (id, before, typed) => { await put(before); await type(typed); const s = await state(); check(!s.open, id, `${at(s)} [${s.items.slice(0, 6)}]`); };
const inWindow = (s) => s.box.l >= 0 && s.box.t >= 0 && s.box.r <= s.W && s.box.b <= s.H;
const apart = (a, c) => !c || a.b <= c.t + 1 || c.b <= a.t + 1 || a.r <= c.l || c.r <= a.l;

/* casos comunes a los dos lenguajes; L = textos del lenguaje */
async function common(L) {
  await put(L.word); await type(L.typed); let s = await state();
  check(s.open && s.sel === 0, "la lista sale al teclear, con la primera marcada");
  await key("ArrowDown"); let d = await state(); await key("ArrowUp"); const u = await state(); await key("ArrowUp"); const w = await state();
  check(d.sel === 1 && u.sel === 0 && w.sel > 1, "flechas arriba y abajo, con vuelta", [d.sel, u.sel, w.sel].join());
  await key("Escape"); d = await state(); check(!d.open && d.v === s.v && await p.locator(SEL).isVisible(), "Esc cierra solo la lista");
  await put(L.word); await type(L.typed); const first = (await state()).items[0]; await key("Tab"); d = await state(); check(!/    $/.test(d.v.slice(0, d.c)) && d.v.length > s.v.length, "Tab acepta", at(d));
  const done = d.v; await put(L.word); await type(L.typed); await key("Enter"); d = await state(); check(d.v === done, "Enter acepta con la lista abierta", at(d));
  await key("Control+z"); d = await state(); check(d.v === s.v || d.v === L.word.replace("|", ""), "Ctrl+Z deshace lo aceptado", at(d));
  await key("Control+y"); d = await state(); check(d.v === done || d.v === s.v, "Ctrl+Y lo rehace", at(d));
  await put(L.word); await type(L.typed); const box = p.locator(".dx-ac:visible .dx-it, .pq-ac:visible .pq-aci").first(); if (await box.count()) await box.click(); d = await state(); check(d.v === done && await p.evaluate((x) => document.activeElement === document.querySelector(x), SEL), "el ratón acepta y el foco sigue en el editor", at(d));
  await put(L.word); await type(L.typed); await key("Shift+Enter"); d = await state(); check(d.v.includes("\n") && !d.v.includes(first + "("), "Mayús+Enter hace un salto de línea", at(d));
  await put(L.word); await type(L.typed); await key("ArrowLeft"); await key("ArrowRight"); await key("End"); await key("Enter"); await tick();
  await put(L.two); await type(L.typed); await key("Home"); d = await state(); check(!d.open, "mover el cursor fuera de la palabra cierra la lista", at(d));
  await put(L.word); await type(L.typed); await key("Backspace"); d = await state(); check(d.open, "sigue abierta al borrar una letra");
  await put(L.word); await p.evaluate((t) => navigator.clipboard.writeText(t), L.paste); await key("Control+v"); d = await state(); check(d.sel < 0, "al pegar no queda nada marcado que Enter pueda aceptar", at(d) + " " + d.sel);
  await type(L.afterPaste); d = await state(); check(d.open, "tras pegar, teclear abre la lista", at(d));
  await put("\n\n\n" + L.word); await type(L.typed); d = await state(); check(d.open, "en varias líneas");
  await put(L.word + ("\n" + L.word.replace("|", "")).repeat(30)); await p.evaluate((x) => { const e = document.querySelector(x); e.setSelectionRange(e.value.length, e.value.length); }, SEL); await type(" " + L.sep + " " + L.typed); d = await state();
  check(d.open && inWindow(d) && apart(d.box, d.sbox), "con desplazamiento: lista abierta y dentro de la ventana", JSON.stringify([d.open, d.box, d.sbox]));
  await put(L.long + "|"); await type(L.typed); await p.waitForTimeout(60); d = await state(); check(d.open && inWindow(d), "línea larguísima: no se cierra ni se sale por la derecha", JSON.stringify(d.box));
  await put(L.empty); await key("Control+Space"); d = await state(); check(d.open, "Ctrl+Espacio la abre sin escribir nada");
  await put("|"); await key("Control+Space"); d = await state(); check(d.open, "Ctrl+Espacio con el editor vacío");
  await put(L.word); await type(L.typed); await p.setViewportSize({ width: 900, height: 520 }); await p.waitForTimeout(80); d = await state(); check(!d.open || inWindow(d), "ventana pequeña: no se sale", JSON.stringify(d.box)); await p.setViewportSize({ width: 1500, height: 860 }); await p.waitForTimeout(80);
}
async function dax(o = {}) {
  const W = o.query ? "EVALUATE ROW(\"x\", " : "";
  await common({ word: W + "1 + |", typed: "SU", two: W + "1 + |", paste: "SUM", afterPaste: "X", sep: "+", long: W + "1 + ".repeat(120), empty: W + "1 + |" });
  await offers("función por el principio", W + "|", "COUNTR", "COUNTROWS");
  await offers("función que faltaba en la lista (NETWORKDAYS)", W + "|", "NETW", "NETWORKDAYS");
  await offers("función con punto (PERCENTILEX.INC)", W + "|", "percentilex.i", "PERCENTILEX.INC");
  let s = await offers("el nombre completo sale el primero", W + "|", "SUM", "SUM"); check(s.items[0] === "SUM" && !!s.help[0], "cada función lleva su ayuda", s.items[0]);
  await put(W + "|"); await type("DIVIDE([x],"); s = await state(); check(/DIVIDE\(numerator, denominator/.test(s.sig), "firma con el parámetro actual", s.sig);
  await put(W + "|"); await type("NETWORKDAYS("); s = await state(); check(/NETWORKDAYS\(start_date/.test(s.sig), "firma de una función que no la tenía", s.sig);
  await put(W + "|"); await type("DIVIDE((1 + "); s = await state(); check(/DIVIDE/.test(s.sig), "firma dentro de un paréntesis anidado", s.sig);
  await takes("aceptar una función ante un paréntesis no lo duplica", W + "SU|(1)", "M", "SUMX", W + "SUMX|(1)");
  await takes("aceptar en mitad de palabra sustituye la palabra", W + "S|MX(1)", "U", "SUMX", W + "SUMX|(1)");
  if (!o.visual) {
    s = await offers("tras un paréntesis", W + "|", "SUM(", "Ventas[Cantidad]"); check(s.sel < 0, "tras un paréntesis nada queda marcado"); check(apart(s.box, s.sbox) && inWindow(s), "la firma y la lista no se tapan");
    await key("Enter"); s = await state(); check(!s.v.includes("Cantidad"), "Enter sin nada marcado no inserta");
    await p.waitForTimeout(500); if (!(await p.locator(SEL).isVisible())) await o.reopen();
    await offers("tras una coma", W + "|", "DIVIDE([Ventas], ", "Ventas");
    await offers("tras un operador", W + "|", "[Ventas] * ", "Ventas");
    await offers("tabla", W + "|", "Prod", "Productos");
    await takes("tabla con espacio: se inserta con comillas", W + "|", "Dim Pro", "Dim Producto", W + "'Dim Producto'|");
    await takes("tabla que se llama como una función", W + "|", "COUNTROWS(dat", "Date", W + "COUNTROWS('Date'|");
    await takes("entre comillas simples", W + "COUNTROWS(|", "'Dim", "Dim Producto", W + "COUNTROWS('Dim Producto'|");
    await takes("comilla simple con apóstrofo en el nombre", W + "COUNTROWS(|", "'O", "O'Higgins", W + "COUNTROWS('O''Higgins'|");
    await takes("comilla simple antes de otra tabla", W + "UNION(|, 'Date')", "'Dim", "Dim Producto", W + "UNION('Dim Producto'|, 'Date')");
    await takes("columna con espacio y acento tras la tabla", W + "MAX('Dim Producto'|", "[Cód", "Código postal", W + "MAX('Dim Producto'[Código postal]|");
    await takes("columna escrita sin acento", W + "MAX('Dim Producto'|", "[codigo", "Código postal", W + "MAX('Dim Producto'[Código postal]|");
    await takes("columna con guion bajo", W + "MAX('Dim Producto'|", "[_id", "_id_interno", W + "MAX('Dim Producto'[_id_interno]|");
    await takes("columna por su nombre, sin tabla", W + "|", "SUM(Cantid", "Ventas[Cantidad]", W + "SUM(Ventas[Cantidad]|");
    await takes("corchete sin cerrar antes de más texto", W + "SUM(|) + Ventas[Cantidad]", "Ventas[Cant", "Cantidad", W + "SUM(Ventas[Cantidad]|) + Ventas[Cantidad]");
    await takes("corchete ya cerrado", W + "SUM(Ventas[|])", "Cant", "Cantidad", W + "SUM(Ventas[Cantidad]|)");
    await offers("medida con espacio tras corchete", W + "|", "[Ventas n", "Ventas netas");
    await takes("medida por su nombre, sin corchete", W + "|", "Ventas net", "Ventas netas", W + "[Ventas netas]|");
    await offers("medida con acento escrita sin él", W + "|", "[ano m", "Año móvil");
    await offers("medida que empieza por guion bajo", W + "|", "_ba", "_base");
  } else {
    await offers("campo del visual tras corchete", "|", "RUNNINGSUM([Ven", "Ventas"); await offers("campo del visual tras un paréntesis", "|", "RUNNINGSUM(", "Ventas"); await offers("eje ROWS / COLUMNS", "|", "RUNNINGSUM([Ventas], ", "ROWS");
    await put("|"); await type("Productos"); s = await state(); check(!s.items.includes("Productos"), "no ofrece tablas del modelo (no son válidas aquí)");
  }
  await offers("VAR declarada", "VAR _total = 1\nRETURN |", "_to", "_total");
  await offers("palabra clave RETURN", "VAR x = 1\n|", "RET", "RETURN");
  await offers("palabra clave VAR", "|", "VA", "VAR");
  await offers("opción de argumento (DATEADD)", W + "DATEADD('Date'[Fecha], -1, |", "MO", "MONTH");
  await silent("no estorba al nombrar una VAR", "|", "VAR su");
  await silent("nada dentro de un texto sin cerrar", W + "|", "\"SU");
  await silent("nada dentro de un texto cerrado", W + "\"a | b\"", "SU");
  await silent("nada dentro de un texto con comillas simples", W + "\"it's |\"", "SU");
  await silent("nada en un comentario de línea //", W + "1 // |", "SU"); await silent("nada en un comentario de línea --", W + "1 -- |", "SU"); await silent("nada en un comentario /* */", W + "1 /* | */", "SU");
  await silent("nada en un número", W + "|", "12");
  await offers("tras cerrar un comentario /* */", W + "/* x */|", "SU", "SUM");
  await offers("tras cerrar un texto", W + "\"a\" & |", "FORM", "FORMAT");
}
async function m(o = {}) {
  const W = o.let ? "let\n    Origen = 1,\n    x = " : "", Z = o.let ? "\nin\n    x" : "";
  await common({ word: W + "1 + |" + (o.let ? "" : ""), typed: "Text.S", two: W + "1 + |", paste: "Text", afterPaste: ".", sep: "+", long: W + "1 + ".repeat(120), empty: W + "1 + |" });
  await offers("función", W + "|" + Z, "Table.Gro", "Table.Group"); await offers("función por la parte final del nombre", W + "|" + Z, "selectrows", "Table.SelectRows");
  let s = await offers("el nombre completo sale el primero", W + "|" + Z, "Text.From", "Text.From"); check(s.items[0] === "Text.From" && !!s.help[0], "cada función lleva su ayuda");
  await put(W + "|" + Z); await type("Text.Range(\"a\", "); s = await state(); check(/Text\.Range\(text, offset/.test(s.sig), "firma con el parámetro actual", s.sig);
  await put(W + "|" + Z); await type("#date("); s = await state(); check(/#date\(year, month, day/.test(s.sig), "firma de #date", s.sig);
  await offers("constructor con #", W + "|" + Z, "#dur", "#duration"); await offers("palabra clave", W + "|" + Z, "othe", "otherwise"); await offers("tipo", W + "type |" + Z, "nu", "number");
  await offers("tras un paréntesis", W + "|" + Z, "Text.From(", "Catalogo"); await offers("tras una coma", W + "|" + Z, "Text.Range(\"a\", ", "Catalogo"); await offers("tras un operador", W + "|" + Z, "1 & ", "Catalogo"); await offers("tras una palabra clave", W + "|" + Z, "if ", "Catalogo");
  await offers("otra consulta", W + "|" + Z, "Catal", "Catalogo"); await takes("consulta con espacio", W + "|" + Z, "Otra", "Otra consulta", W + "#\"Otra consulta\"|" + Z); await takes("nombre entre #\"…\"", W + "|" + Z, "#\"Otra c", "Otra consulta", W + "#\"Otra consulta\"|" + Z);
  await offers("nombre con acento", W + "|" + Z, "Añ", "Año base");
  if (o.steps) await offers("paso de la consulta", W + "|" + Z, "Orig", "Origen");
  if (o.let) { await offers("paso con la consulta a medio escribir", "let\n    Tabla1 = 1,\n    b = |", "Tab", "Tabla1"); await offers("parámetro de una función", "let f = (valor as number) => |", "val", "valor"); }
  if (o.cols) { await offers("columna tras corchete", W + "each |" + Z, "[Cant", "Cantidad"); await takes("columna con espacio y acento", W + "each |" + Z, "[Código p", "Código postal", W + "each [#\"Código postal\"]|" + Z); await takes("columna con corchete ya cerrado", W + "each [|]" + Z, "Cant", "Cantidad", W + "each [Cantidad]|" + Z); }
  await silent("nada dentro de un texto sin cerrar", W + "|", "\"Te"); await silent("nada dentro de un texto cerrado", W + "\"a | b\"" + Z, "Te"); await silent("nada en un comentario de línea //", W + "1 // |", "Te"); await silent("nada en un comentario /* */", W + "1 /* | */" + Z, "Te"); await silent("nada en un número", W + "|" + Z, "12");
  await offers("tras cerrar un comentario /* */", W + "/* x */|" + Z, "Text.Fr", "Text.From");
}
/* posición a posición: Ctrl+Espacio y tecleo tienen que ofrecer algo en todo lugar que no sea texto, comentario, número o nombre nuevo */
async function sweep(lang, texts, letter, fresh) { /* fresh: nombre que el texto define por primera vez */
  const holes = [], leaks = []; let n = 0;
  for (const t of texts) {
    /* escáner propio de la prueba, independiente del editor */
    const mute = new Set(), num = new Set(); let i = 0;
    while (i < t.length) {
      const two = t.slice(i, i + 2); let e = i;
      if (two === "//" || (lang === "dax" && two === "--")) { e = t.indexOf("\n", i); if (e < 0) e = t.length; for (let k = i + 2; k <= e; k++) mute.add(k); num.add(i + 1); i = e; continue; }
      if (two === "/*") { e = t.indexOf("*/", i) + 2; for (let k = i + 2; k < e; k++) mute.add(k); num.add(i + 1); i = e; continue; }
      if (t[i] === '"' || (lang === "m" && two === '#"')) { const q = t[i] === "#"; e = t.indexOf('"', i + (q ? 2 : 1)) + 1; for (let k = i + 1; k < e; k++) (q ? num : mute).add(k); i = e; continue; }
      if (t[i] === "[" || t[i] === "'") { e = t.indexOf(t[i] === "[" ? "]" : "'", i + 1) + 1; for (let k = i + 1; k < e; k++) num.add(-k); i = e; continue; }
      const w = /^[\wÀ-ÿ.#]+/.exec(t.slice(i)); if (w) { e = i + w[0].length; for (let k = i + 1; k <= e; k++) if (/^\d/.test(w[0]) || /VAR\s+$/.test(t.slice(0, i))) num.add(k); i = e; continue; }
      i++;
    }
    for (let k = 1, f = t.indexOf(fresh); k <= fresh.length; k++) num.add(f + k);
    for (let c = 0; c <= t.length; c++) {
      await put(t.slice(0, c) + "|" + t.slice(c)); await key("Control+Space"); const s = await state(); n++;
      if (mute.has(c)) { if (s.open) leaks.push(JSON.stringify(at(s))); } else if (!s.open && !num.has(c) && !(lang === "dax" && /VAR\s+$/.test(t.slice(0, c)))) holes.push(JSON.stringify(at(s)));
      if (!mute.has(c) && !num.has(c) && !num.has(-c) && !/[\wÀ-ÿ.#\]'"]/.test(t[c - 1] || " ") && !/VAR\s+$/.test(t.slice(0, c))) { await key("Escape"); await type(letter); const z = await state(); if (!z.open) holes.push("tecla " + JSON.stringify(at(z))); }
    }
  }
  check(!holes.length, "posición a posición: siempre hay sugerencias", holes.length + "/" + n + " " + holes.slice(0, 5).join("  ")); check(!leaks.length, "posición a posición: nada en textos ni comentarios", leaks.slice(0, 5).join("  "));
}

await p.goto(url); await p.waitForSelector("#menutabs .mt");
await post("/api/import/sample");
await post("/api/calc/table", { name: "Dim Producto", expression: 'SELECTCOLUMNS(Productos, "Código postal", 1, "_id_interno", 2, "Total (%)", 3)' });
await post("/api/calc/table", { name: "Date", expression: 'SELECTCOLUMNS({DATE(2024,1,1)}, "Fecha", [Value])' });
await post("/api/calc/table", { name: "O'Higgins", expression: 'ROW("a", 1)' });
for (const [name, expression] of [["Ventas netas", "[Ventas]"], ["Año móvil", "[Ventas]"], ["_base", "1"]]) await post("/api/measures", { name, home: "Ventas", expression });
const src = 'let\n    Origen = #table({"Producto","Cantidad","Código postal"}, {{"Bici",1,"a"}}),\n    #"Paso dos" = Table.FirstN(Origen, 5)\nin\n    #"Paso dos"';
await post("/api/queries", { name: "Pedidos", m: src, load: true });
for (const [name, mm] of [["Catalogo", "1"], ["Otra consulta", "2"], ["Año base", "3"]]) await post("/api/queries", { name, m: mm, load: false, noload: true });
await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model && S.model.tables.some((t) => t.name === "O'Higgins"));
const fails = async (name, fn) => { ed = name; try { await fn(); } catch (e) { check(false, "el editor se puede probar", String(e.message).split("\n")[0]); await p.evaluate(() => document.querySelectorAll(".rl-dlg,.pq-back").forEach((x) => x.closest(".modal,.md-back,.pq-back")?.remove())); } };

if (!only || only === "dax") {
  for (const [kind, name] of [["measure", "medida"], ["column", "columna calculada"], ["table", "tabla calculada"]]) await fails(name, async () => {
    const open = async () => { await p.evaluate((k) => newCalc(k), kind); SEL = "#fb-expr"; await p.waitForSelector(SEL); };
    await open(); await dax({ reopen: open });
    await put("SUM(Ventas[Cantidad])"); await p.fill("#fb-name", "Prueba " + kind);
    await put(kind === "table" ? 'ROW("a", |)' : "1 + |"); await type("COUNTROWS(Product"); await key("Enter"); let s = await state(); check(s.v.includes("COUNTROWS(Productos"), "Enter con la lista abierta acepta y no confirma", at(s));
    await put(kind === "table" ? 'ROW("a", 1)' : "COUNTROWS(Productos)"); await key("Enter"); await p.waitForFunction(() => document.querySelector("#formulabar").hidden); check(true, "Enter con la lista cerrada confirma");
    await open(); await put(kind === "table" ? "Productos|" : "TRUE|"); await type(" "); await key("Backspace"); await key("Enter"); await p.waitForFunction(() => document.querySelector("#formulabar").hidden, null, { timeout: 4000 }).catch(() => {}); check(await p.evaluate(() => document.querySelector("#formulabar").hidden), "Enter sobre un nombre ya completo confirma", await p.evaluate(() => (document.querySelector("#fb-msg") || {}).textContent));
    await open();
    const pastedName = "Pegar " + kind;
    const pastedExpr = kind === "table" ? 'ROW("a", 2)' : "COUNTROWS(Productos)";
    await p.locator("#fb-name").focus();
    await p.evaluate((formula) => navigator.clipboard.writeText(formula), pastedName + " = " + pastedExpr);
    await key("Control+v");
    check(await p.locator("#fb-name").inputValue() === pastedName && await p.locator(SEL).inputValue() === pastedExpr, "pegar Nombre = fórmula reparte nombre y expresión");
    await key("Enter");
    await p.waitForFunction(() => document.querySelector("#formulabar").hidden);
    check(true, "Enter confirma después de pegar Nombre = fórmula");
  });
  await fails("consulta DAX", async () => {
    await p.evaluate(() => setView("dax")); SEL = "#dax-editor"; await p.waitForSelector(SEL); await dax({ query: true });
    await offers("palabra clave EVALUATE", "|", "EVAL", "EVALUATE"); await offers("palabra clave ORDER BY", "EVALUATE Ventas\n|", "ORD", "ORDER BY"); await offers("MEASURE tras DEFINE", "DEFINE |", "MEA", "MEASURE");
    await offers("columna definida en la propia consulta", "EVALUATE ADDCOLUMNS(Ventas, \"Importe nuevo\", 1) ORDER BY |", "[Imp", "Importe nuevo");
    await put("EVALUATE ROW(\"a\", 1)|"); await key("Control+Enter"); await p.waitForSelector("#view-dax table.grid tbody tr"); check(true, "Ctrl+Enter ejecuta");
    await put("EVALUATE ROW(\"a\", [NoExiste])|"); await key("Control+Enter"); await p.waitForSelector("#view-dax .dax-err"); await p.waitForTimeout(900); check(await p.locator("#view-dax .dx-err").count() > 0, "el error de ejecución sigue subrayado tras la comprobación de sintaxis");
    await sweep("dax", ["DEFINE\n  MEASURE Ventas[x y] = SUM ( Ventas[Cantidad] ) // nota\nEVALUATE\n  VAR _t = FILTER('Dim Producto', \"a b\" <> \"\" && 1.5 >= [Ventas])\n  RETURN /* fin */ _t\nORDER BY [x y] DESC"], "c", "x y");
    const r = await post("/api/dax", { query: "EVALUATE SELECTCOLUMNS(INFO.FUNCTIONS(), \"n\", [FUNCTION_NAME])", limit: 5000 }), engine = [...new Set(r.results[0].rows.map((x) => x[0].toUpperCase()))];
    const bad = await p.evaluate((L) => L.filter((f) => { const c = f === "TRUE" || f === "FALSE" ? { items: [{ l: f }] } : daxContext(f.slice(0, -1) || f, Math.max(1, f.length - 1), false, { kind: "expr", model: () => ({ tables: [], measures: [] }) }); return !c || !c.items.some((x) => x.l === f) || !DAX_SIG[f][1] || !daxSignature(f + "(", f.length + 1); }), engine).catch((e) => ["(" + String(e.message).split("\n")[0] + ")"]);
    check(engine.length > 460 && !bad.length, `las ${engine.length} funciones del motor se ofrecen con firma y ayuda`, bad.slice(0, 8).join());
    await p.evaluate(() => setView("report"));
  });
}
if (!only || only === "dax2") {
  await fails("rol RLS", async () => {
    await p.evaluate(() => { ACT.roles(); }); await p.click("#rl-new-role"); await p.keyboard.press("Enter"); await p.click('.rl-table[data-table="Productos"]'); await p.click("#rl-switch"); SEL = "#rl-dax"; await p.waitForSelector(SEL); await dax({});
    await takes("columna de la tabla del rol", "|", "[Categ", "Categoria", "[Categoria]|"); check(await p.locator("#rl-dax-check").isEnabled(), "aceptar una sugerencia activa «Comprobar»");
    await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model);
  });
  await fails("elemento de cálculo", async () => { await p.evaluate(() => { ACT.newcalcgroup(); }); await p.click("#cg-yes"); SEL = "#cg-expr"; await p.waitForSelector(SEL); await dax({}); });
  await fails("cadena de formato dinámico", async () => { await p.locator("#cg-dyn").check({ force: true }); SEL = "#cg-fmt"; await p.waitForSelector(SEL); await dax({}); await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model); });
  await fails("cálculo visual", async () => {
    await p.evaluate(() => { setView("report"); const v = addVisual("table"); v.fields.groups = [{ table: "Productos", column: "Categoria" }]; v.fields.values = [{ type: "measure", name: "Ventas" }]; v.x = 0; v.y = 0; v.w = 12; v.h = 8; saveReport(); renderCanvas(); S.sel = v.id; renderViz(); }); await p.waitForFunction(() => document.querySelector(`.visual[data-id="${S.sel}"] table tbody tr`), null, { timeout: 20000 });
    await p.evaluate(() => { ACT.vcalc(); }); SEL = "#vc-expr"; await p.waitForSelector(SEL); await p.waitForTimeout(300); await dax({ visual: true });
    await put("RUNNINGSUM([Ventas])"); await p.waitForFunction(() => !document.querySelector("#vc-ok").disabled); await key("Enter"); await p.waitForSelector(".vc-item"); check(await p.locator(".vc-item").count() === 1, "Enter con la lista cerrada aplica el cálculo");
  });
}
if (!only || only === "m") {
  await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model);
  const pq = async () => { await p.evaluate(() => setView("pq")); await p.locator('#view-pq .pq-item[data-name="Pedidos"]').click(); await p.waitForSelector("#view-pq table.pq-grid tbody tr"); await p.waitForTimeout(400); };
  await pq();
  await fails("barra de Binam Queries", async () => {
    SEL = "#pq-formula"; await m({ steps: true, cols: true });
    await put("Table.FirstN(Origen, 3)"); await key("Enter"); await p.waitForTimeout(700); check(await p.evaluate(() => PQ.steps[1].expr) === "Table.FirstN(Origen, 3)", "Enter con la lista cerrada confirma el paso", await p.evaluate(() => PQ.steps.map((s) => s.expr).join("|")));
  });
  await fails("editor avanzado", async () => {
    await p.evaluate(() => { advancedEditor(); }); SEL = ".pq-hlt"; await p.waitForSelector(SEL); await m({ let: true, steps: true, cols: true });
    await offers("función M sin parámetros con ayuda", "|", "Number.Random", "Number.Random");
    await put("|"); await type("Number.Random(");
    const zeroArgs = await state();
    check(zeroArgs.sig.includes("Number.Random()") && zeroArgs.sig.includes("0 parámetros"), "función M sin parámetros con firma", zeroArgs.sig);
    const libraries = new URL("../../pq_m/src/", import.meta.url);
    const names = [...new Set(fs.readdirSync(libraries).filter((name) => /^lib_.*\.rs$/.test(name)).flatMap((name) => {
      const source = fs.readFileSync(new URL(name, libraries), "utf8");
      const registered = source.match(/const NAMES:\s*&\[&str\]\s*=\s*&\[([\s\S]*?)\];/)?.[1] || "";
      return [...registered.matchAll(/"([\w.#]+)"/g)].map((match) => match[1]);
    }))];
    const missing = await p.evaluate((names) => names.filter((name) => {
      const context = mContext(name, name.length, false, { cols: () => [], names: () => [] });
      const item = context?.items.find((item) => item.l === name);
      return !item?.tip || (item.k === "fn" && !mSignature(name + "(", name.length + 1));
    }), names);
    check(names.length > 700 && !missing.length, `las ${names.length} entradas del motor M se ofrecen con ayuda y las funciones del catálogo tienen firma`, missing.slice(0, 12).join(", "));
    await sweep("m", ["let\n  Origen = Table.FirstN(Catalogo, 5), // nota\n  #\"Paso dos\" = Table.AddColumn(Origen, \"a b\", each [Cantidad] * 2.5 /* x */, type number)\nin\n  if true then Origen else #\"Paso dos\""], "t", "Origen");
    await put("|"); await type("x"); await key("Escape"); await key("Escape"); await tick(); check(await p.locator(".pq-dlg").count() === 0, "el segundo Esc cierra el diálogo");
  });
  await fails("columna personalizada", async () => { await p.evaluate(() => { setView("pq"); A.custom(); }); SEL = ".pq-cust textarea"; await p.waitForSelector(SEL); await m({ cols: true }); await p.locator(".pq-dlg .x").click(); });
  await fails("configuración del paso", async () => { await p.evaluate(() => { stepSettings(1); }); SEL = ".pq-form textarea"; await p.waitForSelector(SEL); await m({ steps: true, cols: true }); await p.locator(".pq-dlg .x").click(); });
  await fails("consulta en blanco (Obtener datos)", async () => {
    await p.reload(); await p.waitForSelector("#menutabs .mt"); await p.waitForFunction(() => S.model); await p.click('#menutabs [data-tab="Inicio"]');
    await p.click('.rbtn[data-act="getdata"]'); await p.locator(".mdl-menu button", { hasText: /^Consulta en blanco$/ }).click(); SEL = "#gdf-m";
    await p.waitForSelector(SEL); await m({ let: true, steps: true });
  });
}
ed = "todos"; check(errors.length === 0, "sin errores de consola", errors.slice(0, 3).join(" | "));
fs.writeFileSync(`${out}/suggest-${only || "todo"}.json`, JSON.stringify(matrix, null, 1));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
