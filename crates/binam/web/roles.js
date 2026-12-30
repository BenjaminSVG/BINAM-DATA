"use strict";
/* Binam Data: «Administrar roles de seguridad» y «Ver como roles» (seguridad a nivel de fila). Medido en Desktop 2.159, ver notes/12-roles-medido.md.
   Motor: POST/DELETE /api/roles y as:[rol] + user en /api/query y /api/dax. Cargado antes de chrome.js; todo corre al hacer clic. */

(() => {
const modal = (title, body, foot, cls = "") => {
  document.querySelectorAll(".mdl-modal").forEach((x) => x.remove());
  const m = h("div", { class: "mdl-modal", role: "dialog", "aria-modal": "true", "aria-label": title },
    h("div", { class: "md-box " + cls }, h("div", { class: "md-h" }, h("b", {}, title), h("button", { class: "md-x", "aria-label": tr("Cerrar cuadro de diálogo"), onclick: () => m.dispatchEvent(new Event("x-close")) }, ico("xmark", 14))),
      h("div", { class: "md-b" }, body), h("div", { class: "md-f" }, foot)));
  document.body.append(m);
  return m;
};

/* ---------- reglas visuales <-> DAX ---------- */
const RL_OPS = ["Es Igual A", "No Es Igual Que", "Es Mayor Que", "Es Mayor O Igual Que", "Está En Blanco", "No Está En Blanco", "Es Menor Que", "Es Menor O Igual Que", "En", "No Está En", "Está Vacío", "No Está Vacío"];
const RL_SYM = { "Es Igual A": "==", "No Es Igual Que": "<>", "Es Mayor Que": ">", "Es Mayor O Igual Que": ">=", "Es Menor Que": "<", "Es Menor O Igual Que": "<=" };
const colOf = (t, c) => (S.model.tables.find((x) => x.name === t)?.columns || []).find((x) => x.name === c);
const q = (n) => "[" + n.replace(/]/g, "]]") + "]";
const lit = (t, c, v) => {
  const ty = colOf(t, c)?.type || "text", s = String(v ?? "").trim();
  if (ty === "number") return s;
  if (ty === "bool") return /^(1|true|verdadero|s[ií])$/i.test(s) ? "TRUE()" : "FALSE()";
  if (ty === "date") { const d = s.match(/^(\d{4})-(\d{1,2})-(\d{1,2})/); return d ? `DATE(${+d[1]}, ${+d[2]}, ${+d[3]})` : `DATEVALUE("${s.replace(/"/g, '""')}")`; }
  return '"' + s.replace(/"/g, '""') + '"';
};
function ruleDax(t, r) {
  const c = q(r.col), v = r.val ?? "";
  if (r.op === "Está En Blanco") return `ISBLANK(${c})`;
  if (r.op === "No Está En Blanco") return `NOT(ISBLANK(${c}))`;
  if (r.op === "Está Vacío") return `${c} == ""`;
  if (r.op === "No Está Vacío") return `${c} <> ""`;
  if (r.op === "En" || r.op === "No Está En") { const e = `${c} IN {${String(v).split(",").map((x) => lit(t, r.col, x)).join(", ")}}`; return r.op === "En" ? e : `NOT(${e})`; }
  return `${c} ${RL_SYM[r.op]} ${String(v).trim() === "" ? "" : lit(t, r.col, v)}`.trimEnd();
}
const rulesDax = (t, f) => f.rows.map((r) => ruleDax(t, r)).join(f.all ? " && " : " || ");
// Devuelve las filas si el DAX tiene exactamente la forma que genera el editor visual; si no, null (se abre el editor DAX).
function parseRules(t, dax) {
  const src = String(dax || "").trim();
  if (!src) return { all: true, rows: [] };
  for (const [all, sep] of [[true, " && "], [false, " || "]]) {
    const rows = [];
    for (const part of src.split(sep)) {
      let m, r = null;
      const cols = new Set((S.model.tables.find((x) => x.name === t)?.columns || []).map((c) => c.name));
      const un = (c) => c.replace(/]]/g, "]");
      const val = (s) => { s = s.trim(); return /^"(.*)"$/.test(s) ? s.slice(1, -1).replace(/""/g, '"') : /^DATE\((\d+), (\d+), (\d+)\)$/.test(s) ? s.replace(/^DATE\((\d+), (\d+), (\d+)\)$/, (_, a, b, c2) => `${a}-${String(b).padStart(2, "0")}-${String(c2).padStart(2, "0")}`) : /^(TRUE|FALSE)\(\)$/.test(s) ? (s[0] === "T" ? "verdadero" : "falso") : s; };
      if ((m = part.match(/^ISBLANK\(\[((?:[^\]]|]])+)\]\)$/))) r = { col: un(m[1]), op: "Está En Blanco", val: "" };
      else if ((m = part.match(/^NOT\(ISBLANK\(\[((?:[^\]]|]])+)\]\)\)$/))) r = { col: un(m[1]), op: "No Está En Blanco", val: "" };
      else if ((m = part.match(/^(NOT\()?\[((?:[^\]]|]])+)\] IN \{(.*)\}\)?$/))) r = { col: un(m[2]), op: m[1] ? "No Está En" : "En", val: m[3].split(/, (?=(?:[^"]*"[^"]*")*[^"]*$)/).map(val).join(",") };
      else if ((m = part.match(/^\[((?:[^\]]|]])+)\] (==|<>|>=|<=|>|<)(?: (.*))?$/))) {
        const op = Object.keys(RL_SYM).find((k) => RL_SYM[k] === m[2]);
        r = m[3] === '""' && m[2] === "==" ? { col: un(m[1]), op: "Está Vacío", val: "" } : m[3] === '""' && m[2] === "<>" ? { col: un(m[1]), op: "No Está Vacío", val: "" } : { col: un(m[1]), op, val: val(m[3] ?? "") };
      }
      if (!r || !cols.has(r.col)) return null;
      rows.push(r);
    }
    if (rows.length === 1 && !all) continue; // una sola regla: se interpreta como «Todas»
    if (rows.length && rulesDax(t, { all, rows }) === src) return { all, rows };
  }
  return null;
}

/* ---------- validación ---------- */
async function validate(table, expr) {
  const src = String(expr || "").trim();
  if (!src) return "";
  try { await api("POST", "/api/dax/check", { query: src, kind: "expression" }); } catch (e) { return e.message; }
  try { await api("POST", "/api/dax", { query: `EVALUATE ROW("n", COUNTROWS(FILTER('${table.replace(/'/g, "''")}', ${src})))`, as: [], limit: 1 }); } catch (e) { return e.message; }
  return "";
}

/* ---------- Administrar roles ---------- */
ACT.roles = () => {
  if (!S.model) return;
  const tables = S.model.tables.filter((t) => !/^LocalDateTable_/.test(t.name));
  const saved = (S.model.meta?.roles || []).map((r) => r.name);
  const roles = (S.model.meta?.roles || []).map((r) => ({
    name: r.name, orig: r.name, filters: Object.fromEntries(Object.entries(r.filters || {}).map(([t, e]) => {
      const tn = tables.find((x) => x.name.toLowerCase() === t.toLowerCase())?.name || t, pr = parseRules(tn, e);
      return [tn, pr ? { mode: "rules", ...pr, dax: String(e) } : { mode: "dax", all: true, rows: [], dax: String(e) }];
    })),
  }));
  const deleted = [];
  let selR = roles[0] || null, selT = tables[0]?.name || null, dirty = false, renaming = null;
  const filt = (r, t, make = false) => r.filters[t] || (make ? (r.filters[t] = { mode: "rules", all: true, rows: [], dax: "" }) : null);
  const expr = (r, t) => { const f = filt(r, t); return !f ? "" : f.mode === "dax" ? f.dax : rulesDax(t, f); };
  const dupName = (n) => roles.filter((r) => r.name.toLowerCase() === n.toLowerCase()).length > 1;
  const freeName = (base) => { let n = base, i = 1; while (roles.some((r) => r.name.toLowerCase() === n.toLowerCase())) n = `${base} (${++i})`; return n; };

  const left = h("div", { class: "rl-col rl-roles" }), mid = h("div", { class: "rl-col rl-tables" }), right = h("div", { class: "rl-col rl-rules" });
  const m = modal(tr("Administrar roles de seguridad"), [
    h("p", { class: "rl-desc" }, tr("Cree nuevos roles de seguridad y use filtros para definir las restricciones de datos de nivel de fila.")),
    h("div", { class: "rl-cols" }, left, mid, right)], [], "wide rl-dlg");
  const foot = m.querySelector(".md-f"), saveBtn = h("button", { class: "primary", id: "rl-save", disabled: true, onclick: () => save() }, tr("Guardar"));
  const close = () => { m.remove(); };
  const askClose = () => {
    if (!dirty) return close();
    const c = h("div", { class: "rl-confirm" }, h("b", {}, tr("Guardar cambios")), h("p", {}, tr("Los cambios no guardados se perderán al cerrar la ventana de configuración de seguridad de la fila")),
      h("div", { class: "rl-cbtns" }, h("button", { class: "primary", id: "rl-c-save", onclick: async () => { c.remove(); await save(); } }, tr("Guardar")), h("button", { id: "rl-c-no", onclick: close }, tr("No guardar"))));
    m.querySelector(".md-box").append(c);
  };
  m.addEventListener("x-close", askClose);
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") askClose(); });
  foot.append(h("span", { class: "sp" }), saveBtn, h("button", { id: "rl-close", onclick: askClose }, tr("Cerrar")));

  const touch = () => { dirty = true; saveBtn.disabled = false; };
  const errOf = new Map(); // `${rol}|${tabla}` -> mensaje
  const roleBad = (r) => dupName(r.name) || !r.name.trim() || Object.keys(r.filters).some((t) => errOf.get(r.name + "|" + t));

  async function check(r, t) {
    const e = await validate(t, expr(r, t));
    errOf.set(r.name + "|" + t, e); return e;
  }

  function menu(btn, items) {
    document.querySelectorAll(".rl-menu").forEach((x) => x.remove());
    const b = btn.getBoundingClientRect();
    const mm = h("div", { class: "mdl-menu rl-menu", role: "menu", style: `left:${b.left}px;top:${b.bottom}px;z-index:1100` }, items.map(([t, fn, dis]) => h("button", { role: "menuitem", disabled: !!dis, onclick: (e) => { e.stopPropagation(); mm.remove(); fn(); } }, t)));
    document.body.append(mm);
    setTimeout(() => document.addEventListener("click", () => mm.remove(), { once: true }), 0);
  }

  function drawRoles() {
    const list = roles.map((r) => {
      const isSel = r === selR;
      const nm = renaming === r
        ? h("input", { class: "rl-ren", value: r.name, onclick: (e) => e.stopPropagation(), onkeydown: (e) => { e.stopPropagation(); if (e.key === "Enter") e.target.blur(); if (e.key === "Escape") { renaming = null; drawRoles(); } }, onblur: (e) => { if (renaming === r && e.target.value.trim()) { const old = r.name; r.name = e.target.value.trim(); for (const k of [...errOf.keys()]) if (k.startsWith(old + "|")) { errOf.set(r.name + "|" + k.split("|")[1], errOf.get(k)); errOf.delete(k); } touch(); } renaming = null; drawAll(); } })
        : h("span", { class: "rl-nm" }, r.name);
      const row = h("div", { class: "rl-role" + (isSel ? " on" : ""), "data-role": r.name, onclick: () => { selR = r; drawAll(); } },
        ico("roles", 16), nm, roleBad(r) ? h("span", { class: "rl-warn", title: tr("Hay errores en este rol") }, ico("warn", 13)) : null,
        h("button", { class: "rl-more", "aria-label": tr("Más opciones"), onclick: (e) => { e.stopPropagation(); menu(e.currentTarget, [
          [tr("Cambiar nombre"), () => { renaming = r; selR = r; drawRoles(); left.querySelector(".rl-ren")?.select(); }],
          ["Duplicar", () => { const c = { name: freeName(r.name), orig: null, filters: JSON.parse(JSON.stringify(r.filters)) }; roles.push(c); selR = c; touch(); drawAll(); }],
          ["Eliminar", () => { roles.splice(roles.indexOf(r), 1); if (r.orig) deleted.push(r.orig); selR = roles[0] || null; touch(); drawAll(); }]]); } }, ico("more", 14)));
      return row;
    });
    left.replaceChildren(h("h3", {}, tr("Funciones")), h("button", { class: "rl-new", id: "rl-new-role", title: tr("Nuevo rol"), onclick: () => { const r = { name: freeName(tr("Sin título")), orig: null, filters: {} }; roles.push(r); selR = r; touch(); renaming = r; drawAll(); left.querySelector(".rl-ren")?.select(); } }, ico("plus", 14), " Nuevo"), h("div", { class: "rl-list" }, list));
  }
  function drawTables() {
    mid.replaceChildren(h("h3", {}, tr("Tablas")), h("div", { class: "rl-list" }, selR ? tables.map((t) => {
      const has = !!expr(selR, t.name).trim(), bad = !!errOf.get(selR.name + "|" + t.name);
      return h("div", { class: "rl-table" + (t.name === selT ? " on" : ""), "data-table": t.name, onclick: () => { selT = t.name; drawAll(); } },
        ico("table", 14), h("span", { class: "rl-nm" }, t.name), bad ? h("span", { class: "rl-warn", title: tr("Expresión DAX no válida") }, ico("warn", 13)) : has ? h("span", { class: "rl-fil", title: tr("Esta tabla tiene un filtro") }, ico("filter", 13)) : null,
        h("button", { class: "rl-more", "aria-label": tr("Más opciones"), onclick: (e) => { e.stopPropagation(); const src = roles.filter((o) => o !== selR && expr(o, t.name).trim()); menu(e.currentTarget, src.length ? src.map((o) => [tr("Copiar filtro de tabla desde {0}", o.name), () => { selR.filters[t.name] = JSON.parse(JSON.stringify(o.filters[t.name])); touch(); drawAll(); }]) : [[tr("Copiar filtro de tabla desde..."), () => {}, true]]); } }, ico("more", 14)));
    }) : []));
  }
  function drawRules() {
    if (!selR || !selT) { right.replaceChildren(h("h3", {}, tr("Reglas"))); return; }
    const f = filt(selR, selT), mode = f ? f.mode : "rules";
    const head = h("div", { class: "rl-rh" }, h("h3", {}, tr("Reglas")), h("button", { class: "rl-sw", id: "rl-switch", onclick: () => switchMode() }, mode === "dax" ? tr("Cambiar al editor predeterminado") : tr("Cambiar al editor DAX")));
    if (mode === "dax") return drawDax(head, f);
    const ff = filt(selR, selT, true), rows = ff.rows, anySel = rows.some((r) => r.sel);
    const cols = tables.find((x) => x.name === selT).columns;
    const tb = h("div", { class: "rl-tb", role: "toolbar", "aria-label": tr("Reglas") },
      h("button", { id: "rl-r-new", onclick: () => { rows.push({ col: cols[0]?.name || "", op: "Es Igual A", val: "", sel: false }); touch(); changed(); } }, ico("plus", 13), " Nuevo"),
      h("button", { id: "rl-r-all", disabled: !rows.length, onclick: () => { const on = !rows.every((r) => r.sel); rows.forEach((r) => (r.sel = on)); drawRules(); } }, rows.length && rows.every((r) => r.sel) ? tr("Anular toda la selección") : tr("Seleccionar todo")),
      h("button", { id: "rl-r-del", disabled: !anySel, onclick: () => { ff.rows = rows.filter((r) => !r.sel); touch(); changed(); } }, ico("trash", 13), tr(" Eliminar")),
      h("button", { disabled: true, title: tr("Agrupar reglas aún no está disponible en Binam Data") }, tr("Agrupar")), h("button", { disabled: true, title: tr("Desagrupar reglas aún no está disponible en Binam Data") }, tr("Desagrupar")));
    const sel = (opts, val, on, cls, label = (o) => o) => { const s = h("select", { class: cls }, opts.map((o) => h("option", { value: o }, label(o)))); s.value = val; s.addEventListener("change", () => on(s.value)); return s; };
    const body = !rows.length ? h("p", { class: "muted rl-empty" }, tr("Agregue una regla para filtrar las filas de «{0}».", selT)) : h("div", {},
      h("div", { class: "rl-mode" }, tr("Mostrar datos si "), sel(["Todas", "Cualquiera"], ff.all ? "Todas" : "Cualquiera", (v) => { ff.all = v === "Todas"; touch(); changed(false); }, "rl-all", tr), tr(" de estas reglas son verdaderas")),
      h("div", { class: "rl-grid rl-gh" }, h("span"), h("span"), h("b", {}, tr("Columna")), h("b", {}, tr("Condición")), h("b", {}, tr("Valor")), h("span")),
      rows.map((r, i) => {
        const needsVal = !/Blanco|Vacío/.test(r.op), vin = h("input", { type: "text", class: "rl-val", value: r.val ?? "", disabled: !needsVal, "aria-label": tr("Valor"), oninput: (e) => { r.val = e.target.value; touch(); }, onchange: (e) => { r.val = e.target.value; touch(); changed(false); } });
        return h("div", { class: "rl-grid rl-row", "data-i": i }, h("span", { class: "rl-grab" }, "⠿"),
          h("input", { type: "checkbox", checked: !!r.sel, "aria-label": tr("Seleccionar regla"), onchange: (e) => { r.sel = e.target.checked; drawRules(); } }),
          sel(cols.map((c) => c.name), r.col, (v) => { r.col = v; r.val = ""; touch(); changed(); }, "rl-col-s"), sel(RL_OPS, r.op, (v) => { r.op = v; touch(); changed(); }, "rl-op", tr), vin,
          h("button", { class: "rl-rdel", "aria-label": tr("Eliminar regla"), onclick: () => { rows.splice(i, 1); touch(); changed(); } }, ico("trash", 14)));
      }),
      h("button", { class: "rl-addrow", onclick: () => { rows.push({ col: cols[0]?.name || "", op: "Es Igual A", val: "", sel: false }); touch(); changed(); } }, ico("plus", 13), " Nuevo"));
    right.replaceChildren(head, tb, body);
  }
  // Si el usuario ya está escribiendo un valor cuando termina la comprobación asíncrona, no se reconstruye el panel de reglas (se perdería el foco y el texto aún sin confirmar).
  async function changed(redraw = true) { await check(selR, selT); if (redraw && !right.contains(document.activeElement?.closest?.(".rl-val"))) drawAll(); else { drawRoles(); drawTables(); } }
  async function switchMode() {
    const f = filt(selR, selT, true);
    if (f.mode === "rules") { f.dax = rulesDax(selT, f); f.mode = "dax"; }
    else { const pr = parseRules(selT, f.dax); if (!pr && f.dax.trim() && !await DLG.confirm(tr("El filtro DAX no se puede mostrar con el editor predeterminado. ¿Descartar el filtro y empezar de nuevo?"), { ok: "Descartar", danger: true })) return; Object.assign(f, pr || { all: true, rows: [], dax: "" }); f.mode = "rules"; }
    drawAll();
  }
  function drawDax(head, f) {
    const ta = h("textarea", { class: "rl-dax", id: "rl-dax", spellcheck: "false", "aria-label": tr("Expresión de filtro DAX") });
    ta.value = f.dax;
    const msg = h("div", { class: "rl-msg" }), err = errOf.get(selR.name + "|" + selT);
    const show = (e) => { msg.className = "rl-msg" + (e ? " bad" : ""); msg.replaceChildren(h("span", { class: "rl-ic" }, e ? ico("xmark", 12) : ico("info", 12)), e || "Filtre los datos que puede ver este rol escribiendo una expresión de filtro DAX que devuelva un valor Verdadero/Falso. Por ejemplo: [Entity ID] = \"Value\""); };
    show(err);
    f.ok ??= f.dax; // último confirmado con ✓: a él vuelve «Descartar»
    const ok = h("button", { class: "rl-ok", id: "rl-dax-check", title: tr("Comprobar expresión DAX"), "aria-label": tr("Comprobar expresión DAX"), disabled: f.dax === f.ok, onclick: async () => {
      f.dax = f.ok = ta.value; touch(); const e = await check(selR, selT); ok.disabled = true; show(e); drawRoles(); drawTables();
    } }, ico("chk", 13));
    const no = h("button", { class: "rl-no", id: "rl-dax-cancel", title: tr("Descartar los cambios"), "aria-label": tr("Descartar los cambios"), onclick: () => { ta.value = f.dax = f.ok; ok.disabled = true; show(errOf.get(selR.name + "|" + selT)); } }, ico("xmark", 13));
    // lo escrito se guarda en el borrador al momento: cambiar de tabla/rol o Guardar sin pulsar ✓ no lo pierde
    ta.addEventListener("input", () => { f.dax = ta.value; touch(); ok.disabled = false; }); DaxEd.suggest(ta, { home: () => selT });
    right.replaceChildren(head, h("div", { class: "rl-dtools" }, ok, no), ta, msg);
  }
  const drawAll = () => { drawRoles(); drawTables(); drawRules(); };

  async function save() {
    for (const r of roles) {
      if (!r.name.trim()) { toast(tr("Hay un rol sin nombre."), true); return; }
      if (dupName(r.name)) { toast(tr("Ya existe un rol llamado «") + r.name + "».", true); return; }
    }
    for (const r of roles) for (const t of Object.keys(r.filters)) if (await check(r, t)) { selR = r; selT = t; drawAll(); toast(tr("Corrija las expresiones DAX con error antes de guardar."), true); return; }
    try {
      let mdl = null;
      for (const n of new Set([...deleted, ...roles.filter((r) => r.orig && r.orig !== r.name).map((r) => r.orig)])) mdl = await api("DELETE", "/api/roles?name=" + encodeURIComponent(n));
      for (const r of roles) {
        const filters = {}; for (const t of Object.keys(r.filters)) { const e = expr(r, t).trim(); if (e) filters[t] = e; }
        mdl = await api("POST", "/api/roles", { name: r.name.trim(), filters });
      }
      if (mdl) S.model = mdl;
      if (S.viewAs && S.viewAs.roles.some((n) => !(S.model.meta?.roles || []).some((x) => x.name === n))) ACT.stopViewAs(true);
      toast(tr("Roles guardados"));
      close(); renderAll();
    } catch (e) { toast(e.message, true); }
  }

  drawAll();
  for (const r of roles) for (const t of Object.keys(r.filters)) check(r, t).then(() => drawAll());
  void saved;
};

/* ---------- Ver como roles ---------- */
const bar = () => {
  let b = document.getElementById("viewasbar");
  if (!b) { b = h("div", { id: "viewasbar", class: "loadband viewasbar", role: "status", hidden: true }); const sh = document.querySelector(".shell"); if (sh) sh.before(b); }
  return b;
};
function renderBar() {
  const b = bar(), v = S.viewAs;
  b.hidden = !v;
  if (!v) { b.replaceChildren(); return; }
  const parts = [...v.roles.length ? [tr("rol: {0}", v.roles.join(", "))] : [], ...v.user ? [tr("usuario: {0}", v.user)] : []];
  b.replaceChildren(h("span", { class: "msg" }, tr("Ahora está viendo los datos como {0}.", parts.join(" · "))), h("button", { class: "link", id: "viewas-stop", onclick: () => ACT.stopViewAs() }, tr("Detener la visualización")));
}
ACT.stopViewAs = (silent) => { S.viewAs = null; renderBar(); if (!silent) renderAll(); };
ACT.viewas = () => {
  if (!S.model) return;
  const defs = (S.model.meta?.roles || []).map((r) => r.name), cur = S.viewAs || { roles: [], user: "" };
  const none = h("input", { type: "checkbox", id: "va-none", checked: !S.viewAs }), other = h("input", { type: "checkbox", id: "va-other", checked: !!cur.user }),
    uin = h("input", { type: "text", id: "va-user", class: "va-user", value: cur.user || "", "aria-label": tr("Nombre de usuario"), hidden: !cur.user });
  const rbox = defs.map((n) => h("input", { type: "checkbox", "data-role": n, checked: cur.roles.includes(n) }));
  const sync = (who) => {
    if (who === none && none.checked) { rbox.forEach((x) => (x.checked = false)); other.checked = false; }
    else if (who !== none && who.checked) none.checked = false;
    if (!rbox.some((x) => x.checked) && !other.checked) none.checked = true;
    uin.hidden = !other.checked;
  };
  [none, other, ...rbox].forEach((x) => x.addEventListener("change", () => sync(x)));
  const m = modal(tr("Ver como roles"), [h("div", { class: "va-list" },
    h("label", { class: "va-row" }, none, tr(" Ninguno")),
    rbox.map((x) => h("label", { class: "va-row" }, x, " " + x.dataset.role)),
    h("div", { class: "va-row" }, h("label", {}, other, tr(" Otro usuario")), uin))], [], "va-dlg");
  m.addEventListener("x-close", () => m.remove());
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") m.remove(); });
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "va-ok", onclick: () => {
    const roles = rbox.filter((x) => x.checked).map((x) => x.dataset.role), user = other.checked ? uin.value.trim() : "";
    m.remove();
    S.viewAs = roles.length || user ? { roles, user } : null;
    renderBar(); renderAll();
  } }, tr("Aceptar")), h("button", { id: "va-cancel", onclick: () => m.remove() }, tr("Cancelar")));
};
})();
