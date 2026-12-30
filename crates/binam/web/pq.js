"use strict";
const pqClean = (op, ...args) => PQ_CLEAN_TEMPLATES[op].replace(/\$(\d)/g, (_, i) => args[i]);
/* Binam Data Power Query view: query list, ribbon, data grid with column profile, applied steps, formula bar and dialogs.
   Every UI action appends a step of M text to the current query; the M text is the single source of truth. */

/* ================= M text helpers ================= */
const MKW = new Set("and as each else error false if in is let meta not null or otherwise section shared then true try type".split(" "));
const mStr = (s) => '"' + String(s).replace(/#\(/g, "#(#)(").replace(/"/g, '""').replace(/\r?\n/g, "#(lf)").replace(/\t/g, "#(tab)") + '"';
const mId = (n) => (/^[A-Za-z_][A-Za-z0-9_]*$/.test(n) && !MKW.has(n) ? n : '#"' + String(n).replace(/"/g, '""') + '"');
const mFld = (c) => "[" + mId(c) + "]";
const mList = (a) => "{" + a.join(", ") + "}";
const mCols = (a) => mList(a.map(mStr));
const mNum = (s) => String(s).trim().replace(",", ".");
const isNum = (s) => /^-?\d+([.,]\d+)?$/.test(String(s).trim());
/* literal typed by the user: number, null, true/false or text */
const mLit = (s) => (isNum(s) ? mNum(s) : /^(null|true|false)$/.test(String(s).trim()) ? String(s).trim() : mStr(s));
const mDecode = (s) => (s.startsWith('#"') ? s.slice(2, -1).replace(/""/g, '"') : s);

/* tokens: ws, cm (comment), str, qid (#"x"), id (names, keywords, numbers), op */
function mTok(src) {
  const t = [], n = src.length;
  let i = 0;
  const quoted = (j) => { while (j < n) { if (src[j] === '"') { if (src[j + 1] === '"') j += 2; else return j + 1; } else j++; } return n; };
  while (i < n) {
    const c = src[i], s = i;
    if (/\s/.test(c)) { while (i < n && /\s/.test(src[i])) i++; t.push({ k: "ws", s, e: i }); }
    else if (c === "/" && src[i + 1] === "/") { while (i < n && src[i] !== "\n") i++; t.push({ k: "cm", s, e: i }); }
    else if (c === "/" && src[i + 1] === "*") { const j = src.indexOf("*/", i + 2); i = j < 0 ? n : j + 2; t.push({ k: "cm", s, e: i }); }
    else if (c === '"') { i = quoted(i + 1); t.push({ k: "str", s, e: i }); }
    else if (c === "#" && src[i + 1] === '"') { i = quoted(i + 2); t.push({ k: "qid", s, e: i }); }
    else if (/[A-Za-z_#]/.test(c) || c > "\u007f") { i++; while (i < n && (/[A-Za-z0-9_.]/.test(src[i]) || src[i] > "\u007f")) i++; t.push({ k: "id", s, e: i }); }
    else if (/[0-9]/.test(c)) { i++; while (i < n && (/[0-9_]/.test(src[i]) || (src[i] === "." && /[0-9]/.test(src[i + 1] || "")) || (/[eE]/.test(src[i]) && /[-+0-9]/.test(src[i + 1] || "")))) i++; t.push({ k: "id", s, e: i }); }
    else { i++; t.push({ k: "op", s, e: i }); }
  }
  return t;
}

/* top-level `let a = ..., b = ... in r` -> { steps: [{name, expr}], result } or null */
function parseLet(src) {
  const tk = mTok(src), txt = (x) => src.slice(x.s, x.e);
  let p = 0;
  const sig = () => { while (p < tk.length && (tk[p].k === "ws" || tk[p].k === "cm")) p++; return tk[p]; };
  let t = sig();
  if (!t || t.k !== "id" || txt(t) !== "let") return null;
  p++;
  const steps = [];
  for (;;) {
    t = sig();
    if (!t) return null;
    if (t.k === "id" && txt(t) === "in") { p++; break; }
    if (t.k !== "id" && t.k !== "qid") return null;
    const name = mDecode(txt(t));
    p++;
    t = sig();
    if (!t || txt(t) !== "=") return null;
    p++;
    const es = p;
    let depth = 0, lets = 0;
    for (;;) {
      const x = tk[p];
      if (!x) return null;
      if (x.k === "ws" || x.k === "cm") { p++; continue; }
      const s = txt(x);
      if (x.k === "op" && "([{".includes(s)) depth++;
      else if (x.k === "op" && ")]}".includes(s)) depth--;
      else if (x.k === "id" && s === "let") lets++;
      else if (x.k === "id" && s === "in") { if (lets > 0) lets--; else if (depth === 0) break; }
      else if (x.k === "op" && s === "," && depth === 0 && lets === 0) break;
      p++;
    }
    steps.push({ name, expr: src.slice(tk[es] ? tk[es].s : 0, tk[p].s).trim() });
    if (txt(tk[p]) === ",") p++;
  }
  const r = sig();
  const result = r ? src.slice(r.s).trim() : "";
  return steps.length && result ? { steps, result } : null;
}
function buildLet(steps, result) {
  return "let\n" + steps.map((s, i) => "    " + mId(s.name) + " = " + s.expr + (i < steps.length - 1 ? "," : "")).join("\n") + "\nin\n    " + result;
}
/* rename identifier references (not record fields) */
function renameIn(expr, from, to) {
  const tk = mTok(expr);
  let out = "", prev = "";
  for (const x of tk) {
    let s = expr.slice(x.s, x.e);
    if ((x.k === "id" || x.k === "qid") && mDecode(s) === from && prev !== "[") s = mId(to);
    out += s;
    if (x.k !== "ws" && x.k !== "cm") prev = s;
  }
  return out;
}
/* first identifier of `expr` that names one of `names` (the step it takes as input) */
function inputOf(expr, names) {
  for (const x of mTok(expr)) if (x.k === "id" || x.k === "qid") { const d = mDecode(expr.slice(x.s, x.e)); if (names.includes(d)) return d; }
  return null;
}
const uniqName = (base, taken) => { if (!taken.includes(base)) return base; let k = 1; while (taken.includes(base + k)) k++; return base + k; };
const isParam = (m) => /IsParameterQuery/.test(m || "") && /\bmeta\b/.test(m || "");

/* ================= state ================= */
const PQ = { list: [], cur: null, steps: [], sel: 0, run: null, err: null, status: [], selCols: [], anchor: null, dirty: false, tok: 0, tab: "Inicio", closedGroups: {}, groups: [],
  opts: { quality: true, dist: true, profile: false, formula: true, settings: true, queries: true, mono: false, ws: true, intellisense: true }, diag: null, clip: null, errCell: null, previewAt: null };
const curQ = () => PQ.list.find((q) => q.name === PQ.cur) || null;
const colNames = () => (PQ.run ? PQ.run.columns : []);
const others = () => PQ.list.filter((q) => q.name !== PQ.cur).map(({ name, m }) => ({ name, m }));
const pe = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");

/* extra icons (original glyphs on the 24 grid) */
Object.assign(ICON, {
  qcols: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M9 4v16M15 4v16"/><path class="fa" opacity=".35" d="M9 4h6v16H9z"/>',
  qrows: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M3 14h18"/><path class="fa" opacity=".35" d="M3 9h18v5H3z"/>',
  qsortaz: '<path d="M6 4v14M3.5 15.5 6 18l2.5-2.5"/><path class="a" d="M13 5h4l-4 5h4M13 20v-5l2-3 2 3v5M13 17.5h4"/>',
  qsortza: '<path d="M6 4v14M3.5 15.5 6 18l2.5-2.5"/><path class="a" d="M13 12h4l-4 5h4M13 11V6l2-3 2 3v5M13 8.5h4"/>',
  qgroup: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18"/><path class="b" d="M16 11.5h-5l3 3.5-3 3.5h5"/>',
  qsplit: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18"/><path class="a" d="M12 4v16M8 14l-3 0M16 14h3"/>',
  qtype: '<rect x="3" y="4" width="18" height="16" rx="1"/><text x="12" y="15.5" text-anchor="middle" class="fk" font-size="8" font-weight="700" font-family="Segoe UI,sans-serif">123</text>',
  qhdr: '<rect x="3" y="4" width="18" height="16" rx="1"/><path class="fa" opacity=".45" d="M3 4h18v5H3z"/><path d="M3 9h18M3 14h18M9 9v11M15 9v11"/><path class="b" d="M12 20v0"/>',
  qreplace: '<rect x="3" y="4" width="18" height="16" rx="1"/><path class="a" d="M7 10h9l-2-2M17 15H8l2 2"/>',
  qmerge: '<rect x="3" y="3" width="10" height="8" rx="1"/><rect x="11" y="13" width="10" height="8" rx="1"/><path class="a" d="M8 11v3a2 2 0 0 0 2 2h1"/>',
  qappend: '<rect x="4" y="3" width="16" height="7" rx="1"/><rect x="4" y="14" width="16" height="7" rx="1"/><path class="c" d="M12 10.5v3M10.5 12h3"/>',
  qfiles: '<path d="M5 4h8l3 3v10H5z"/><path d="M9 8h8l3 3v10H9z" class="a"/>',
  qparam: '<rect x="3" y="4" width="18" height="16" rx="1"/><text x="12" y="16" text-anchor="middle" class="fk" font-size="9" font-weight="700" font-style="italic" font-family="Segoe UI,sans-serif">fx</text>',
  qprops: '<rect x="4" y="3" width="16" height="18" rx="1.5"/><path d="M8 8h8M8 12h8M8 16h5"/>',
  qadv: '<rect x="3" y="4" width="18" height="16" rx="1.5"/><path class="a" d="m9 9-3 3 3 3M15 9l3 3-3 3M13 8l-2 8"/>',
  qmanage: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M3 14h18"/><path class="b" d="m14 20 6-6 2 2-6 6-3 1z"/>',
  qfilld: '<rect x="3" y="3" width="18" height="18" rx="1"/><path d="M3 9h18M3 15h18"/><path class="a" d="M12 10.5v6M9.5 14.5l2.5 2.5 2.5-2.5"/>',
  qfillu: '<rect x="3" y="3" width="18" height="18" rx="1"/><path d="M3 9h18M3 15h18"/><path class="a" d="M12 18.5v-6M9.5 14.5l2.5-2.5 2.5 2.5"/>',
  qpivot: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M9 4v16"/><path class="a" d="M12 12h6l-2-2M18 12l-2 2"/>',
  qunpivot: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M9 4v16"/><path class="a" d="M18 12h-6l2-2M12 12l2 2"/>',
  qtrans: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M9 4v16"/><path class="a" d="M12 12l6 6M14 18h4v-4"/>',
  qcustom: '<rect x="3" y="4" width="14" height="16" rx="1"/><path d="M3 9h14M10 4v16"/><text x="20" y="9" text-anchor="middle" class="fk" font-size="7" font-weight="700" font-style="italic" font-family="Segoe UI,sans-serif">fx</text><path class="c" d="M19 14v6M16 17h6"/>',
  qcond: '<rect x="3" y="4" width="14" height="16" rx="1"/><path d="M3 9h14M10 4v16"/><path class="b" d="M19 12v4M19 18.5v.5"/>',
  qindex: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M9 4v16"/><path class="a" d="M5.5 12h1v5M5 17h3"/>',
  qdup: '<rect x="3" y="4" width="9" height="16" rx="1"/><rect x="12" y="4" width="9" height="16" rx="1" class="a"/>',
  qfmt: '<text x="11" y="17" text-anchor="middle" class="fk" font-size="13" font-weight="700" font-family="Segoe UI,sans-serif">Aa</text><path class="a" d="M3 20h18"/>',
  qext: '<rect x="3" y="6" width="18" height="12" rx="1"/><path class="a" d="M7 12h4M14 9v6M17 9v6"/>',
  qdate: '<rect x="4" y="5" width="16" height="15" rx="1"/><path d="M4 10h16M9 3v4M15 3v4"/><path class="a" d="M8 14h2M12 14h2M8 17h2"/>',
  qnum: '<rect x="3" y="4" width="18" height="16" rx="1"/><path class="a" d="M12 7v10M7 12h10"/>',
  qround: '<rect x="3" y="4" width="18" height="16" rx="1"/><text x="12" y="16" text-anchor="middle" class="fk" font-size="8" font-weight="700" font-family="Segoe UI,sans-serif">0,5</text>',
  qsrc: '<ellipse class="a" cx="12" cy="6" rx="7" ry="3"/><path class="a" d="M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6"/><path class="b" d="M19 14v7M15.5 17.5h7"/>',
  qdel: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18"/><path class="a" d="m9 12 6 6M15 12l-6 6" stroke="#c8453c"/>',
  qchoose: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M9 4v16M15 4v16"/><path class="c" d="m5 12 1.5 1.5L9 10.5"/>',
  qtable: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18M3 14h18M9 4v16M15 4v16"/><path class="fa" opacity=".4" d="M3 4h18v5H3z"/>',
  qfolder: '<path d="M3 6h6l2 2h10v11H3z"/>',
  qgear: '<circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M18.4 5.6l-2.1 2.1M7.7 16.3l-2.1 2.1"/>',
  qx: '<path d="m6 6 12 12M18 6 6 18"/>',
  qwarn: '<path d="M12 4 2.5 20h19z"/><path d="M12 10v5M12 17.5v.5" stroke-width="2"/>',
  qfunc: '<text x="12" y="17" text-anchor="middle" class="fk" font-size="13" font-weight="700" font-style="italic" font-family="Segoe UI,sans-serif">fx</text>',
  qcheck: '<path d="m5 12 4.5 4.5L19 7"/>',
  qdiag: '<path d="M3 20V8M3 20h18"/><path class="a" d="m6 15 4-4 3 3 6-7"/>',
});

/* ================= popup menus ================= */
let POP = null;
function closePop() { if (POP) { POP.remove(); POP = null; } document.querySelectorAll(".pq-pop").forEach((e) => e.remove()); }
function menuEl(items, depth = 0) {
  const box = h("div", { class: "pq-pop pq-menu", role: "menu" });
  for (const it of items) {
    if (!it) continue;
    if (it === "-") { box.append(h("div", { class: "pq-sep" })); continue; }
    if (it.hd) { box.append(h("div", { class: "pq-mh" }, tr(it.hd))); continue; }
    const row = h("div", { class: "pq-mi" + (it.dis ? " dis" : "") + (it.on ? " on" : "") + (it.big ? " lg" : ""), role: "menuitem", title: (it.tip && tr(it.tip)) || (it.dis ? tr("Aún no disponible en Binam Data") : null) },
      h("span", { class: "mi-i" }, it.typeIcon ? gl(it.typeIcon) : it.on ? ico("qcheck", 12) : it.i ? ico(it.i, it.big ? 24 : 16) : null), h("span", { class: "mi-l" }, it.l == null ? it.l : (it.raw ? it.l : tr(it.l))), it.sub ? ico("chevR", 11) : null);
    if (it.sub) {
      row.setAttribute("aria-haspopup", "menu");
      let subEl = null;
      const open = () => { if (it.dis) return; box.querySelectorAll(":scope > .pq-menu").forEach((e) => e.remove()); subEl = menuEl(typeof it.sub === "function" ? it.sub() : it.sub, depth + 1); subEl.trigger = row; box.append(subEl); const r = row.getBoundingClientRect(); popPlace(subEl, r.right - 2, r.top - 4, r.left + 2); };
      row.addEventListener("mouseenter", open); row.addEventListener("click", (e) => { e.stopPropagation(); open(); });
    } else {
      row.addEventListener("mouseenter", () => box.querySelectorAll(":scope > .pq-menu").forEach((e) => e.remove()));
      row.addEventListener("click", (e) => { e.stopPropagation(); if (it.dis) return; closePop(); it.fn && it.fn(); });
    }
    box.append(row);
  }
  return box;
}
function popPlace(el, x, y, altRight) {
  el.style.left = x + "px"; el.style.top = y + "px";
  if (!el.parentElement) document.body.append(el);
  const r = el.getBoundingClientRect();
  if (r.right > innerWidth - 4) el.style.left = Math.max(4, altRight != null ? altRight - r.width : innerWidth - r.width - 4) + "px";
  if (r.bottom > innerHeight - 4) el.style.top = Math.max(4, innerHeight - r.height - 4) + "px";
}
function popMenu(x, y, items) { closePop(); POP = menuEl(items); popPlace(POP, x, y); }
function popAt(el, items) { const r = el.getBoundingClientRect(); popMenu(r.left, r.bottom, items); }
document.addEventListener("mousedown", (e) => { if (POP && !e.target.closest(".pq-pop")) closePop(); }, true);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") return closePop();
  if (!POP?.matches(".pq-menu") || !["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft", "Enter"].includes(e.key)) return;
  e.preventDefault(); e.stopImmediatePropagation();
  const box = document.activeElement.closest(".pq-menu") || POP;
  const items = [...box.querySelectorAll(":scope > .pq-mi:not(.dis)")];
  const focus = el => { if (el) { el.tabIndex = -1; el.focus(); } };
  const i = items.indexOf(document.activeElement);
  if (e.key === "ArrowLeft") {
    if (box !== POP) { focus(box.trigger); box.remove(); }
    return;
  }
  if (e.key === "Enter" || e.key === "ArrowRight") {
    const row = items[i];
    if (row && (e.key === "Enter" || row.hasAttribute("aria-haspopup"))) row.click();
    const sub = box.querySelector(":scope > .pq-menu");
    if (sub) focus(sub.querySelector(".pq-mi:not(.dis)"));
    return;
  }
  box.querySelector(":scope > .pq-menu")?.remove();
  const up = e.key === "ArrowUp";
  focus(items[((i < 0 && up ? 0 : i) + (up ? -1 : 1) + items.length) % items.length]);
}, true);

/* ================= dialogs ================= */
function pqDlg(title, body, o = {}) {
  closePop();
  title = tr(title);
  return new Promise((res) => {
    const err = h("div", { class: "pq-derr", role: "alert" });
    const done = (v) => { back.remove(); res(v); };
    const tryClose = async () => { if (o.guard && !(await o.guard())) { const f = box.querySelector("input,textarea,select"); if (f) f.focus(); return; } done(null); };
    const okb = h("button", { class: "primary", "data-ok": "1", onclick: async () => { err.textContent = ""; try { const v = o.onok ? await o.onok() : true; if (v !== false) done(v === undefined ? true : v); } catch (e) { err.textContent = e.message || String(e); } } }, tr(o.ok || "Aceptar"));
    const box = h("div", { class: "pq-dlg" + (o.wide ? " wide" : "") + (o.cls ? " " + o.cls : ""), role: "dialog", "aria-modal": "true", "aria-label": title },
      h("div", { class: "pq-dh" }, h("span", {}, title), h("button", { class: "ghost x", "aria-label": tr("Cerrar"), onclick: tryClose }, ico("qx", 12))),
      h("div", { class: "pq-db" }, body), err,
      h("div", { class: "pq-df" }, o.extra || null, h("span", { class: "grow" }), o.ok === null ? null : okb, o.cancel === null ? null : h("button", { onclick: () => done(null) }, tr(o.cancel || tr("Cancelar")))));
    const back = h("div", { class: "pq-back", onkeydown: (e) => { if (e.key === "Escape") { e.stopPropagation(); tryClose(); } else if (e.key === "Enter" && !e.shiftKey && !/TEXTAREA|BUTTON/.test(e.target.tagName) && !e.target.closest(".no-enter")) { e.preventDefault(); okb.click(); } } }, box);
    document.body.append(back);
    const f = box.querySelector("input:not([type=checkbox]):not([type=radio]),textarea,select") || okb;
    setTimeout(() => f.focus(), 0);
  });
}
const frow = (label, el, hint) => h("label", { class: "pq-frow" }, h("span", { class: "fl" }, label), el, hint ? h("small", { class: "muted" }, hint) : null);
const inp = (v = "", a = {}) => h("input", { value: v, spellcheck: false, ...a });
const sel = (opts, v) => h("select", {}, opts.map((o) => { const [val, lab] = Array.isArray(o) ? o : [o, o]; return h("option", { value: val, selected: val === v }, lab); }));
const chk = (label, on = false) => { const c = h("input", { type: "checkbox", checked: on }); return Object.assign(h("label", { class: "pq-chk" }, c, label), { box: c }); };
/* grupo de botones de opción {el,get,set}; opts = [[valor, rótulo]] */
const radioGroup = (name, opts, v, onchange) => {
  const rs = opts.map(([val, lab]) => { const r = h("input", { type: "radio", name, value: val, checked: val === v }); if (onchange) r.addEventListener("change", onchange); return [val, r, h("label", { class: "pq-chk" }, r, lab)]; });
  return { el: h("div", { class: "pq-radcol" }, rs.map((x) => x[2])), get: () => (rs.find((x) => x[1].checked) || rs[0])[0], set: (val) => rs.forEach((x) => (x[1].checked = x[0] === val)) };
};
/* sección plegable «Opciones avanzadas» como en Desktop (triángulo ▷/▽) */
const advFold = (label, ...kids) => h("details", { class: "pq-fold" }, h("summary", {}, label), h("div", { class: "pq-foldb" }, kids));
const cselOpts = () => colNames().map((c) => [c, c]);
/* checkbox list of items; returns { el, get() } */
function checkList(items, on = []) {
  const boxes = items.map((it) => { const c = h("input", { type: "checkbox", checked: on.includes(it) }); return [it, c, h("label", { class: "pq-chk" }, c, it)]; });
  const all = h("input", { type: "checkbox", checked: boxes.length && boxes.every((b) => b[1].checked) });
  all.addEventListener("change", () => boxes.forEach((b) => (b[1].checked = all.checked)));
  return { el: h("div", { class: "pq-clist" }, h("label", { class: "pq-chk strong" }, all, "(Seleccionar todo)"), boxes.map((b) => b[2])), get: () => boxes.filter((b) => b[1].checked).map((b) => b[0]) };
}
/* declarative form: fields [{id,label,type,value,options,hint}] -> values object or null */
async function form(title, fields, o = {}) {
  const ctl = {}, rows = fields.map((f) => {
    const t = f.type || "text";
    const c = t === "select" ? sel(f.options, f.value) : t === "textarea" ? h("textarea", { rows: f.rows || 4, spellcheck: false }, f.value || "") : t === "check" ? chk(f.label, f.value) : t === "cols" ? checkList(f.options || colNames(), f.value || []) : inp(f.value ?? "", t === "number" ? { type: "number", step: "any" } : {});
    ctl[f.id] = { f, c };
    if (f.m) mSuggest(c);
    if (t === "check") return c;
    if (t === "cols") return h("div", { class: "pq-frow" }, h("span", { class: "fl" }, f.label), c.el);
    if (f.dep) c.addEventListener("change", () => f.dep(ctl));
    return frow(f.label, c, f.hint);
  });
  if (o.intro) rows.unshift(h("p", { class: "muted pq-intro" }, o.intro));
  const get = () => Object.fromEntries(Object.entries(ctl).map(([k, { f, c }]) => [k, f.type === "check" ? c.box.checked : f.type === "cols" ? c.get() : f.type === "number" ? (c.value === "" ? NaN : +c.value) : c.value]));
  const r = await pqDlg(title, h("div", { class: "pq-form" }, rows), { ok: o.ok, wide: o.wide, onok: () => { const v = get(); if (o.check) { const m = o.check(v); if (m) throw new Error(tr(m)); } return v; } });
  return r === null ? null : r;
}
const confirmDlg = (title, msg, ok = tr("Aceptar")) => pqDlg(title, h("p", { class: "pq-msg" }, msg), { ok }).then((r) => r !== null);

/* ================= column profile (from the previewed rows) ================= */
const TYNAME = { text: "Texto", int: "Número entero", num: "Número decimal", cur: "Divisa", pct: "Porcentaje", bool: "Verdadero/Falso", date: "Fecha", datetime: "Fecha/Hora", dtz: "Fecha/hora/zona", time: "Tiempo", dur: "Duración", bin: "Binario", list: "Lista", rec: "Registro", tab: "Tabla", any: "Cualquiera" };
const TYSHORT = { text: "ABC", int: "123", num: "1.2", cur: "$", pct: "%", bool: "V/F", any: "ABC\n123", list: "[ ]", rec: "{ }", tab: "▦", bin: "01" };
const TYM = [["Número decimal", "type number"], ["Divisa", "Currency.Type"], ["Número entero", "Int64.Type"], ["Porcentaje", "Percentage.Type"], "-", ["Fecha/Hora", "type datetime"], ["Fecha", "type date"], ["Tiempo", "type time"], ["Fecha/hora/zona", "type datetimezone"], ["Duración", "type duration"], "-", ["Texto", "type text"], ["Verdadero/Falso", "type logical"], "-", ["Binario", "type binary"]];
const DECL = { Int64: "int", Int32: "int", Int16: "int", Int8: "int", Byte: "int", number: "num", Double: "num", Decimal: "num", Single: "num", Currency: "cur", Percentage: "pct", text: "text", logical: "bool", date: "date", datetime: "datetime", datetimezone: "dtz", time: "time", duration: "dur", binary: "bin", list: "list", record: "rec", table: "tab" };
const tyKey = (i) => DECL[((PQ.run.types || [])[i] || "any").replace("nullable ", "")] || "any";
const isNumKey = (k) => k === "int" || k === "num" || k === "cur" || k === "pct";
const colKind = (i) => (PQ.run.kinds || [])[i] || "any";
const iserr = (v) => v !== null && typeof v === "object";
const cellEmpty = (v) => v === null || v === "";

function colStats(i) {
  const run = PQ.run;
  run.stats = run.stats || [];
  if (run.stats[i]) return run.stats[i];
  const cnt = new Map(), nums = [];
  let err = 0, empty = 0;
  for (const r of run.rows) {
    const v = r[i];
    if (iserr(v)) err++; else if (cellEmpty(v)) empty++; else { cnt.set(v, (cnt.get(v) || 0) + 1); if (typeof v === "number") nums.push(v); }
  }
  const n = run.rows.length, valid = n - err - empty;
  let unique = 0;
  cnt.forEach((c) => { if (c === 1) unique++; });
  const s = { n, valid, err, empty, distinct: cnt.size, unique, cnt };
  if (valid && nums.length === valid) {
    const sum = nums.reduce((a, b) => a + b, 0), avg = sum / valid;
    Object.assign(s, { min: Math.min(...nums), max: Math.max(...nums), avg, sd: valid > 1 ? Math.sqrt(nums.reduce((a, b) => a + (b - avg) ** 2, 0) / (valid - 1)) : 0, num: true });
  } else if (valid) {
    const ks = [...cnt.keys()].sort((a, b) => String(a).localeCompare(String(b), "es"));
    s.min = ks[0]; s.max = ks[ks.length - 1];
  }
  return (run.stats[i] = s);
}
/* bars for the distribution: [{label, n}] */
function colDist(i) {
  const s = colStats(i);
  let ent = [...s.cnt.entries()];
  ent.sort((a, b) => (typeof a[0] === "number" && typeof b[0] === "number" ? a[0] - b[0] : String(a[0]).localeCompare(String(b[0]), "es")));
  if (ent.length <= 24) return ent.map(([l, n]) => ({ label: l, n }));
  if (s.num) {
    const k = 20, w = (s.max - s.min) / k || 1, bins = Array.from({ length: k }, (_, j) => ({ label: fmt(s.min + j * w) + " – " + fmt(s.min + (j + 1) * w), n: 0 }));
    ent.forEach(([v, n]) => { bins[Math.min(k - 1, Math.floor((v - s.min) / w))].n += n; });
    return bins;
  }
  return ent.sort((a, b) => b[1] - a[1]).slice(0, 24).sort((a, b) => String(a[0]).localeCompare(String(b[0]), "es")).map(([l, n]) => ({ label: l, n }));
}
const pct = (a, n) => (n ? Math.round((a / n) * 100) : 0) + "%";
function showCell(v, k) {
  if (typeof v === "number") return String(v).replace(".", NUM_DEC);
  if (typeof v === "boolean") return v ? "VERDADERO" : "FALSO";
  if (typeof v === "string") {
    let m;
    if (k === "date" && (m = v.match(/^(\d{4})-(\d\d)-(\d\d)$/))) return `${m[3]}/${m[2]}/${m[1]}`;
    if ((k === "datetime" || k === "datetimezone") && (m = v.match(/^(\d{4})-(\d\d)-(\d\d)T(.*)$/))) return `${m[3]}/${m[2]}/${m[1]} ${m[4]}`;
  }
  return String(v);
}
/* cultura de las consultas del proyecto; de ella sale el orden día/mes o mes/día */
const pqCulture = () => S.model?.meta?.sourceQueryCulture || S.model?.meta?.culture || S.model?.culture || "es-ES";
function slashDate(v, culture) {
  const m = /^(\d{1,2})\/(\d{1,2})\/(\d{4})$/.exec(v);
  if (!m) return false;
  const [d, mo] = /^en-US$/i.test(culture) ? [+m[2], +m[1]] : [+m[1], +m[2]], x = new Date(Date.UTC(+m[3], mo - 1, d));
  return x.getUTCMonth() === mo - 1 && x.getUTCDate() === d;
}
/* números escritos como texto: con los separadores de la cultura («1.234,50» en es-ES) o, si no encajan, con punto decimal (en-US).
   `culture` es la que hay que pasar a la conversión; null = no depende de ella */
function numberReading(vals) {
  const culture = pqCulture(), parts = new Intl.NumberFormat(culture, { useGrouping: "always" }).formatToParts(1000000.5);
  const sep = (type, other) => (parts.find((p) => p.type === type)?.value || other).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const d = sep("decimal", "."), g = sep("group", ",");
  const local = new RegExp(`^-?(\\d+|[1-9]\\d{0,2}(${g}\\d{3})+)(${d}\\d+)?$`);
  if (vals.every((v) => local.test(v))) {
    const marked = vals.some((v) => /[^\d-]/.test(v));
    return { type: vals.some((v) => new RegExp(d).test(v)) ? "type number" : "Int64.Type", culture: marked ? culture : null };
  }
  // en es-ES, «1.234» junto a «12.5» es ambiguo: se queda como texto
  const grouped = new RegExp(`^-?[1-9]\\d{0,2}(\\.\\d{3})+$`);
  if (vals.every((v) => /^-?\d+(\.\d+)?$/.test(v)) && !(g === "\\." && vals.some((v) => grouped.test(v)))) return { type: "type number", culture: vals.some((v) => v.includes(".")) ? "en-US" : null };
  return null;
}
/* guess the type of a text column from the previewed values */
function detectType(i) {
  const vals = PQ.run.rows.map((r) => r[i]).filter((v) => !cellEmpty(v) && !iserr(v));
  if (!vals.length) return null;
  if (vals.every((v) => typeof v === "number")) return vals.every(Number.isInteger) ? "Int64.Type" : "type number";
  if (vals.every((v) => typeof v === "boolean")) return "type logical";
  if (!vals.every((v) => typeof v === "string")) return null;
  if (vals.every((v) => /^-?\d+$/.test(v.trim()) && v.trim().length < 16)) return "Int64.Type";
  const num = numberReading(vals.map((v) => v.trim()));
  if (num) return num.type;
  if (vals.every((v) => /^\d{4}-\d\d-\d\d(?:T00:00:00)?$/.test(v.trim()) || slashDate(v.trim(), pqCulture()))) return "type date";
  // fecha y hora, aunque alguna fila sea una medianoche y venga como solo fecha
  if (vals.every((v) => /^\d{4}-\d\d-\d\d(T\d\d:\d\d(:\d\d)?.*)?$/.test(v.trim())) && vals.some((v) => v.includes("T"))) return "type datetime";
  if (vals.every((v) => /^(true|false)$/i.test(v.trim()))) return "type logical";
  return "type text";
}

/* ================= query + step editing ================= */
function touch() { PQ.dirty = true; renderQueries(); }
function setStatusMsg(t) { const e = $("#pq-foot-l"); if (e) e.textContent = t; }

async function refresh() {
  const q = curQ(), my = ++PQ.tok;
  PQ.selCols = PQ.selCols.filter((c) => colNames().includes(c));
  if (!q) { PQ.run = null; PQ.err = null; PQ.steps = []; pqRender(); return; }
  if (isParam(q.m)) { PQ.run = null; PQ.err = null; PQ.steps = []; pqRender(); return; }
  if (q.storage === "directQuery") { PQ.run = null; PQ.err = null; PQ.steps = (parseLet(q.m) || { steps: [] }).steps; PQ.status = []; pqRender(); return; } // DirectQuery: la vista previa no ejecuta M ni consulta el origen
  const parsed = parseLet(q.m);
  PQ.steps = parsed ? parsed.steps : [];
  if (PQ.sel >= PQ.steps.length || PQ.sel < 0) PQ.sel = Math.max(0, PQ.steps.length - 1);
  const names = PQ.steps.map((s) => s.name), selName = PQ.steps.length ? names[PQ.sel] : null, oth = others();
  setStatusMsg(tr("Cargando vista previa…"));
  const t0 = performance.now();
  const [r, st] = await Promise.allSettled([api("POST", "/api/m/run", { m: q.m, step: selName, limit: 1000, queries: oth }), PQ.steps.length ? api("POST", "/api/m/steps", { m: q.m, steps: names, queries: oth }) : Promise.resolve({ steps: [] })]);
  if (my !== PQ.tok) return;
  PQ.status = st.status === "fulfilled" ? st.value.steps : [];
  // Pasos de script «not_evaluated» (sin confirmar al pedir los pasos): si la vista previa ya obtuvo la confirmación, se piden de nuevo (la caché del servidor evita otra ejecución).
  if (st.status === "fulfilled" && PQ.status.some((x) => x && x.status === "not_evaluated") && window.ScriptConfirm && ScriptConfirm.confirmed()) {
    try { PQ.status = (await api("POST", "/api/m/steps", { m: q.m, steps: names, queries: oth })).steps; } catch (e) { /* se queda el estado neutro */ }
    if (my !== PQ.tok) return;
  }
  if (r.status === "fulfilled") { PQ.run = r.value; PQ.err = null; PQ.previewAt = new Date(); if (PQ.diag) PQ.diag.log.push({ q: q.name, s: selName || "(consulta)", ms: Math.round(performance.now() - t0), n: r.value.total }); }
  else { PQ.err = r.reason.message; PQ.run = null; PQ.errCell = null; }
  PQ.selCols = PQ.selCols.filter((c) => colNames().includes(c));
  pqRender();
}
/* replace the M text of the current query */
function commit(text, sel) {
  const q = curQ();
  q.m = text; PQ.dirty = true;
  if (sel != null) PQ.sel = sel;
  return refresh();
}
function wrapped(q) { return parseLet(q.m) || { steps: [{ name: tr("Origen"), expr: q.m.trim() || '""' }], result: "Origen" }; }
/* append steps (or insert after the selected one): defs = [[baseName, P => expr], ...] */
async function addSteps(defs, o = {}) {
  const q = curQ();
  if (!q) { toast(tr("Crea o selecciona una consulta primero"), true); return; }
  if (isParam(q.m)) { toast(tr("Un parámetro no admite transformaciones"), true); return; }
  const parsed = wrapped(q), steps = parsed.steps;
  let idx = Math.min(PQ.sel, steps.length - 1);
  if (idx < 0) idx = steps.length - 1;
  const atEnd = idx === steps.length - 1;
  if (!atEnd && !(await confirmDlg(tr("Insertar paso"), tr("Está insertando un paso intermedio. Los pasos posteriores pueden dejar de funcionar. ¿Insertar paso?"), "Insertar"))) return;
  const taken = steps.map((s) => s.name), ins = [];
  let prev = steps[idx].name;
  for (const [base, make] of defs) {
    const nm = uniqName(tr(base), taken.concat(ins.map((x) => x.name)));
    ins.push({ name: nm, expr: make(mId(prev)) });
    prev = nm;
  }
  let result = parsed.result;
  if (atEnd) result = mId(prev);
  else { const old = steps[idx].name; for (let k = idx + 1; k < steps.length; k++) steps[k].expr = renameIn(steps[k].expr, old, prev); result = renameIn(result, old, prev); }
  steps.splice(idx + 1, 0, ...ins);
  return commit(buildLet(steps, result), idx + ins.length);
}
const addStep = (base, make) => addSteps([[base, make]]);
async function mutate(fn, sel) {
  const q = curQ(); if (!q) return;
  const p = wrapped(q);
  const r = fn(p);
  if (r === false) return;
  return commit(buildLet(p.steps, p.result), sel != null ? sel : PQ.sel);
}
function renameStep(i, nn) {
  nn = (nn || "").trim();
  const old = PQ.steps[i].name;
  if (!nn || nn === old) return;
  if (PQ.steps.some((s, k) => k !== i && s.name === nn)) { toast(tr("Ya existe un paso con ese nombre"), true); return; }
  return mutate((p) => { p.steps[i].name = nn; p.steps.forEach((s) => (s.expr = renameIn(s.expr, old, nn))); p.result = renameIn(p.result, old, nn); });
}
function deleteStep(i, toEnd) {
  if (PQ.steps.length <= 1 && !toEnd) { toast(tr("La consulta necesita al menos un paso"), true); return; }
  return mutate((p) => {
    if (toEnd) { p.steps.splice(i); if (!p.steps.length) return false; p.result = mId(p.steps[p.steps.length - 1].name); return; }
    const d = p.steps[i], before = p.steps.slice(0, i).map((s) => s.name), input = inputOf(d.expr, before);
    p.steps.splice(i, 1);
    if (input) { p.steps.forEach((s, k) => { if (k >= i) s.expr = renameIn(s.expr, d.name, input); }); p.result = renameIn(p.result, d.name, input); }
    else if (i === p.steps.length) p.result = mId(p.steps[p.steps.length - 1].name);
  }, Math.max(0, Math.min(i, PQ.steps.length - 2)));
}
function moveStep(i, dir) {
  const j = i + dir;
  if (j < 0 || j >= PQ.steps.length) return;
  const lo = Math.min(i, j), hi = Math.max(i, j);
  return mutate((p) => {
    const a = p.steps[lo], b = p.steps[hi], names = p.steps.map((s) => s.name), before = names.slice(0, lo);
    if (inputOf(b.expr, names.slice(0, hi)) === a.name) {
      const inA = inputOf(a.expr, before);
      b.expr = renameIn(b.expr, a.name, inA || a.name);
      if (inA) a.expr = renameIn(a.expr, inA, b.name);
      for (let k = hi + 1; k < p.steps.length; k++) p.steps[k].expr = renameIn(p.steps[k].expr, b.name, a.name);
      p.result = renameIn(p.result, b.name, a.name);
    }
    p.steps[lo] = b; p.steps[hi] = a;
  }, j);
}
async function insertAfter(i) {
  const nm = uniqName(tr("Paso insertado"), PQ.steps.map((s) => s.name));
  await mutate((p) => {
    const old = p.steps[i].name;
    for (let k = i + 1; k < p.steps.length; k++) p.steps[k].expr = renameIn(p.steps[k].expr, old, nm);
    p.result = renameIn(p.result, old, nm);
    p.steps.splice(i + 1, 0, { name: nm, expr: mId(old) });
    if (i === p.steps.length - 2) p.result = mId(nm);
  }, i + 1);
  const f = $("#pq-formula"); if (f) f.focus();
}
function setStepExpr(i, expr) {
  expr = expr.replace(/^\s*=\s*/, "").trim();
  if (!expr || expr === PQ.steps[i].expr) return;
  return mutate((p) => { p.steps[i].expr = expr; }, i);
}
const selStepName = () => (PQ.steps.length ? PQ.steps[Math.min(PQ.sel, PQ.steps.length - 1)].name : null);

/* ================= queries ================= */
// también contra las tablas del modelo sin consulta (ejemplo, CSV): una consulta nueva no puede reemplazarlas
const uniqQuery = (base) => {
  const taken = PQ.list.map((q) => q.name).concat((S.model?.tables || []).map((t) => t.name)), low = new Set(taken.map((n) => n.toLowerCase()));
  let name = base;
  for (let k = 1; low.has(name.toLowerCase()); k++) name = base + k;
  return name;
};
/* Nombres que la app escribe en el M que genera (pasos y variables), en el idioma de la interfaz; las cadenas y el código del usuario no se tocan */
const M_EN = { Origen: "Source", "Navegación": "Navigation", Quitadas: "Removed", Tablas: "Tables", Encabezados: "Headers", '#"Encabezados promovidos"': '#"Promoted Headers"',
  '#"Tipo cambiado"': '#"Changed Type"', '#"Convertido en tabla"': '#"Converted to Table"' };
const localM = (m) => (I18N.lang !== "en" ? m : m.replace(/#?"(?:[^"]|"")*"|[\p{L}_][\p{L}\p{N}_]*/gu, (t) => (Object.hasOwn(M_EN, t) ? M_EN[t] : t)));
function newQuery(name, m, group, keep) {
  if (!keep) m = localM(m); // keep: la consulta es copia o texto del usuario
  const q = { name: uniqQuery(name), m, group: group || null, noload: false };
  PQ.list.push(q); PQ.cur = q.name; PQ.sel = Math.max(0, (parseLet(m)?.steps.length || 1) - 1); PQ.selCols = []; PQ.dirty = true;
  return refresh();
}
function selectQuery(name) { PQ.cur = name; PQ.sel = 1e9; PQ.selCols = []; PQ.anchor = null; refresh(); }
function renameQuery(q, nn) {
  nn = (nn || "").trim();
  if (!nn || nn === q.name) return;
  if (PQ.list.some((x) => x !== q && x.name.toLowerCase() === nn.toLowerCase())) { toast(tr("Ya existe una consulta con ese nombre"), true); return; }
  const old = q.name;
  PQ.list.forEach((x) => { if (x !== q) x.m = renameIn(x.m, old, nn); });
  q.name = nn; if (PQ.cur === old) PQ.cur = nn;
  PQ.dirty = true; refresh();
}
async function deleteQuery(q) {
  if (!(await confirmDlg(tr("Eliminar consulta"), `¿Eliminar la consulta «${q.name}»?` + (PQ.list.some((x) => x !== q && renameIn(x.m, q.name, "\u0001") !== x.m) ? tr(" Otras consultas hacen referencia a ella y dejarán de funcionar.") : ""), "Eliminar"))) return;
  PQ.list = PQ.list.filter((x) => x !== q);
  if (PQ.cur === q.name) PQ.cur = PQ.list.length ? PQ.list[0].name : null;
  PQ.dirty = true; PQ.sel = 1e9; refresh();
}
/* «Crear función...» (documentado: los parámetros que usa la consulta pasan a ser argumentos; sin parámetros, función sin argumentos).
   Los argumentos se llaman como los parámetros, así que el cuerpo queda igual. La función no se carga en el modelo. */
const M_PTYPES = { Number: "number", Text: "text", Date: "date", DateTime: "datetime", Logical: "logical" };
async function createFunction(q) {
  const params = PQ.list.filter((x) => x !== q && isParam(x.m) && renameIn(q.m, x.name, "\u0001") !== q.m);
  const v = await form(tr("Crear función"), [{ id: "n", label: tr("Nombre de la función"), value: "fn " + q.name }], { check: (x) => (!x.n.trim() ? tr("Escribe un nombre") : PQ.list.some((y) => y.name.toLowerCase() === x.n.trim().toLowerCase()) ? tr("Ya existe una consulta con ese nombre") : "") });
  if (!v) return;
  const arg = (p) => { const t = M_PTYPES[/Type\s*=\s*"([^"]*)"/.exec(p.m)?.[1]]; return mId(p.name) + (t ? " as " + t : ""); };
  const fn = { name: v.n.trim(), m: `(${params.map(arg).join(", ")}) =>\n${q.m}`, group: q.group || null, noload: true };
  PQ.list.push(fn); PQ.cur = fn.name; PQ.sel = 1e9; PQ.selCols = []; PQ.dirty = true;
  return refresh();
}
const dupQuery = (q) => newQuery(q.name + " (2)", q.m, q.group, true);
const refQuery = (q) => newQuery(q.name + " (2)", `let\n    Origen = ${mId(q.name)}\nin\n    Origen`, q.group);
async function groupQuery(q, g) {
  if (g === "\u0000new") { const v = await form("Nuevo grupo", [{ id: "n", label: tr("Nombre del grupo"), value: "" }], { check: (v) => (v.n.trim() ? "" : "Escribe un nombre") }); if (!v) return; g = v.n.trim(); }
  q.group = g || null; PQ.dirty = true; renderQueries();
}
const groupNames = () => [...new Set(PQ.list.map((q) => q.group).filter(Boolean).concat(PQ.groups))];

/* parameters: `value meta [IsParameterQuery=true, Type="Number", IsParameterQueryRequired=true]` */
const PTYPES = [["Any", "Cualquiera"], ["Text", "Texto"], ["Number", "Número decimal"], ["Int", "Número entero"], ["DateTime", "Fecha y hora"], ["Date", "Fecha"], ["Logical", "Verdadero o falso"]];
const mItems = (t) => { const o = []; const re = /"((?:[^"]|"")*)"|(-?\d+(?:\.\d+)?)/g; let x; while ((x = re.exec(t))) o.push(x[1] != null ? x[1].replace(/""/g, '"') : x[2]); return o; };
function paramInfo(m) {
  const mt = (m || "").match(/^([\s\S]*?)\s+meta\s*\[([\s\S]*)\]\s*$/);
  if (!mt) return null;
  const lit = mt[1].trim(), ty = (mt[2].match(/Type\s*=\s*"([^"]*)"/) || [])[1] || "Any", req = !/IsParameterQueryRequired\s*=\s*false/.test(mt[2]);
  const desc = ((mt[2].match(/Description\s*=\s*"((?:[^"]|"")*)"/) || [])[1] || "").replace(/""/g, '"'), lm = mt[2].match(/List\s*=\s*\{([\s\S]*?)\}/), list = lm ? mItems(lm[1]) : null;
  let value = lit, type = ty;
  let x;
  if (/^"/.test(lit)) value = lit.slice(1, -1).replace(/""/g, '"');
  else if ((x = lit.match(/^#date\((\d+),\s*(\d+),\s*(\d+)\)$/))) { value = `${x[1]}-${String(x[2]).padStart(2, "0")}-${String(x[3]).padStart(2, "0")}`; type = "Date"; }
  else if ((x = lit.match(/^#datetime\((\d+),\s*(\d+),\s*(\d+),\s*(\d+),\s*(\d+),\s*(\d+)\)$/))) { value = `${x[1]}-${String(x[2]).padStart(2, "0")}-${String(x[3]).padStart(2, "0")} ${x[4]}:${x[5]}:${x[6]}`; type = "DateTime"; }
  else if (ty === "Number" && /^-?\d+$/.test(lit)) type = "Int";
  return { value, type: type === "Time" ? "Any" : type, required: req, desc, list };
}
function paramLit(value, type) {
  if (type === "Text") return mStr(value);
  if (type === "Number" || type === "Int") { if (!isNum(value)) throw new Error(tr("Escribe un número válido")); return mNum(value); }
  if (type === "Date") { const x = String(value).match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/); if (!x) throw new Error(tr("La fecha debe ser AAAA-MM-DD")); return `#date(${+x[1]}, ${+x[2]}, ${+x[3]})`; }
  if (type === "DateTime") { const x = String(value).match(/^(\d{4})-(\d{1,2})-(\d{1,2})[ T](\d{1,2}):(\d{1,2})(?::(\d{1,2}))?$/); if (!x) throw new Error(tr("La fecha y hora debe ser AAAA-MM-DD HH:MM:SS")); return `#datetime(${+x[1]}, ${+x[2]}, ${+x[3]}, ${+x[4]}, ${+x[5]}, ${+(x[6] || 0)})`; }
  if (type === "Logical") return /^(true|verdadero|1)$/i.test(String(value).trim()) ? "true" : "false";
  return isNum(value) ? mNum(value) : mStr(value);
}
function paramM(value, type, required = true, o = {}) {
  const lit = paramLit(value, type), mty = type === "Int" ? "Number" : type;
  const meta = ["IsParameterQuery=true"];
  if (o.desc) meta.push(`Description=${mStr(o.desc)}`);
  if (o.list && o.list.length) meta.push(`List=${mList(o.list.map((x) => paramLit(x, type)))}`, `DefaultValue=${lit}`);
  meta.push(`Type="${mty}"`, `IsParameterQueryRequired=${required}`);
  return `${lit} meta [${meta.join(", ")}]`;
}
/* ================= transformations (each appends M steps) ================= */
function needCols(n = 1) {
  if (!PQ.run || !PQ.run.columns.length) { toast(tr("No hay una tabla en la vista previa"), true); return null; }
  if (PQ.selCols.length < n) { toast(n > 1 ? `Selecciona al menos ${n} columnas` : tr("Selecciona una columna primero"), true); return null; }
  return PQ.selCols.filter((c) => colNames().includes(c));
}
const needTable = () => (PQ.run && PQ.run.columns.length ? true : (toast(tr("No hay una tabla en la vista previa"), true), false));
const tyOfKind = (k) => ({ int: "Int64.Type", number: "type nullable number", text: "type nullable text", bool: "type nullable logical", date: "type nullable date", datetime: "type nullable datetime" }[k] || "type any");
const tyExprOf = (i) => ({ int: "Int64.Type", num: "type number", cur: "Currency.Type", pct: "Percentage.Type", text: "type text", bool: "type logical", date: "type date", datetime: "type datetime", dtz: "type datetimezone", time: "type time", dur: "type duration" }[tyKey(i)]);
const numField = (id, label, value) => ({ id, label, type: "number", value });
const posInt = (v, k = "n") => (Number.isFinite(v[k]) && v[k] >= 0 ? "" : tr("Escribe un número válido"));

const TX = "type text", I64 = "Int64.Type", NUM = "type number", DTY = "type date";
const pqFn = (l, n, ref, ty, o = {}) => ({ l, n, ref, ty, ...o });
const nOp = (l, n, op, def, ty = NUM) => ({ l: l + "...", n, p: [numField("v", "Valor", def)], call: (x, v) => `${x} ${op} ${v.v}`, ty });
const delimSkip = (l, n, fnm) => ({ l, n, p: [{ id: "d", label: tr("Delimitador") }, numField("k", tr("Número de delimitadores que se omitirán"), 0)], call: (x, v) => `${fnm}(${x}, ${mStr(v.d)}${v.k ? ", " + v.k : ""})`, ty: TX });
const OPS = {
  format: [
    pqFn(tr("minúsculas"), "Texto en minúsculas", "Text.Lower", TX), pqFn("MAYÚSCULAS", "Texto en mayúsculas", "Text.Upper", TX),
    pqFn(tr("Poner En Mayúsculas Cada Palabra"), "Cada palabra en mayúscula", "Text.Proper", TX), pqFn("Recortar", "Texto recortado", "Text.Trim", TX), pqFn("Limpiar", "Texto limpio", "Text.Clean", TX), "-",
    { l: tr("Agregar prefijo"), n: "Prefijo agregado", p: [{ id: "v", label: tr("Valor") }], call: (x, v) => `${mStr(v.v)} & ${x}`, ty: TX },
    { l: tr("Agregar sufijo"), n: "Sufijo agregado", p: [{ id: "v", label: tr("Valor") }], call: (x, v) => `${x} & ${mStr(v.v)}`, ty: TX }],
  extract: [
    { l: tr("Longitud"), n: "Longitud insertada", call: (x) => `Text.Length(${x})`, ty: I64 },
    { l: tr("Primeros caracteres..."), n: "Primeros caracteres extraídos", p: [numField("n", "Recuento", 1)], call: (x, v) => `Text.Start(${x}, ${v.n})`, ty: TX },
    { l: tr("Últimos caracteres..."), n: "Últimos caracteres extraídos", p: [numField("n", "Recuento", 1)], call: (x, v) => `Text.End(${x}, ${v.n})`, ty: TX },
    { l: tr("Intervalo..."), n: "Intervalo extraído", p: [numField("i", tr("Índice inicial"), 0), numField("n", tr("Número de caracteres"), 1)], call: (x, v) => `Text.Middle(${x}, ${v.i}, ${v.n})`, ty: TX }, "-",
    delimSkip(tr("Texto antes del delimitador..."), tr("Texto antes del delimitador"), "Text.BeforeDelimiter"),
    delimSkip(tr("Texto después del delimitador..."), tr("Texto después del delimitador"), "Text.AfterDelimiter"),
    { l: tr("Texto entre delimitadores..."), n: "Texto entre delimitadores", p: [{ id: "a", label: tr("Delimitador inicial") }, { id: "b", label: tr("Delimitador final") }], call: (x, v) => `Text.BetweenDelimiters(${x}, ${mStr(v.a)}, ${mStr(v.b)})`, ty: TX }],
  parse: [pqFn("JSON", "Analizado como JSON", "Json.Document", null), pqFn("XML", "Analizado como XML", "Xml.Tables", null)],
  date: [
    pqFn("Solo fecha", "Solo fecha", "DateTime.Date", DTY), "-",
    { l: tr("Año"), sub: [pqFn("Año", "Año", "Date.Year", I64), pqFn("Inicio del año", "Inicio del año", "Date.StartOfYear", DTY), pqFn("Fin del año", "Fin del año", "Date.EndOfYear", DTY)] },
    { l: tr("Trimestre"), sub: [pqFn("Trimestre del año", "Trimestre del año", "Date.QuarterOfYear", I64), pqFn("Inicio del trimestre", "Inicio del trimestre", "Date.StartOfQuarter", DTY), pqFn("Fin del trimestre", "Fin del trimestre", "Date.EndOfQuarter", DTY)] },
    { l: tr("Mes"), sub: [pqFn("Mes", "Mes", "Date.Month", I64), pqFn("Inicio del mes", "Inicio del mes", "Date.StartOfMonth", DTY), pqFn("Fin del mes", "Fin del mes", "Date.EndOfMonth", DTY), pqFn("Días del mes", "Días del mes", "Date.DaysInMonth", I64), pqFn("Nombre del mes", "Nombre del mes", "Date.MonthName", TX)] },
    { l: tr("Semana"), sub: [pqFn("Semana del año", "Semana del año", "Date.WeekOfYear", I64), pqFn("Semana del mes", "Semana del mes", "Date.WeekOfMonth", I64), pqFn("Inicio de la semana", "Inicio de la semana", "Date.StartOfWeek", DTY), pqFn("Fin de la semana", "Fin de la semana", "Date.EndOfWeek", DTY)] },
    { l: tr("Día"), sub: [pqFn("Día", "Día", "Date.Day", I64), pqFn("Día de la semana", "Día de la semana", "Date.DayOfWeek", I64), pqFn("Día del año", "Día del año", "Date.DayOfYear", I64), pqFn("Inicio del día", "Inicio del día", "Date.StartOfDay", DTY), pqFn("Fin del día", "Fin del día", "Date.EndOfDay", DTY), pqFn("Nombre del día", "Nombre del día", "Date.DayOfWeekName", TX)] }],
  time: [pqFn("Solo hora", "Solo hora", "DateTime.Time", "type time"), "-", pqFn("Hora", "Hora", "Time.Hour", I64), pqFn("Minuto", "Minuto", "Time.Minute", I64), pqFn("Segundo", "Segundo", "Time.Second", I64), "-",
    pqFn("Inicio de la hora", "Inicio de la hora", "Time.StartOfHour", "type time"), pqFn("Fin de la hora", "Fin de la hora", "Time.EndOfHour", "type time")],
  dur: [pqFn("Días", "Días", "Duration.Days", I64), pqFn("Horas", "Horas", "Duration.Hours", I64), pqFn("Minutos", "Minutos", "Duration.Minutes", I64), pqFn("Segundos", "Segundos", "Duration.Seconds", I64), "-",
    { l: tr("Duración total de años"), n: "Años totales", call: (x) => `Duration.TotalDays(${x}) / 365`, ty: NUM }, pqFn(tr("Duración total de días"), "Días totales", "Duration.TotalDays", NUM), pqFn(tr("Duración total de horas"), "Horas totales", "Duration.TotalHours", NUM),
    pqFn(tr("Duración total de minutos"), "Minutos totales", "Duration.TotalMinutes", NUM), pqFn(tr("Duración total de segundos"), "Segundos totales", "Duration.TotalSeconds", NUM), "-",
    { l: tr("Multiplicar..."), n: "Duración multiplicada", p: [numField("v", "Valor", 2)], call: (x, v) => `${x} * ${v.v}`, ty: "type duration" }, { l: tr("Dividir..."), n: "Duración dividida", p: [numField("v", "Valor", 2)], call: (x, v) => `${x} / ${v.v}`, ty: "type duration" }],
  std: [nOp("Agregar", "Suma", "+", 1), nOp("Multiplicar", tr("Multiplicación"), "*", 1), nOp("Restar", "Resta", "-", 1), nOp("Dividir", tr("División"), "/", 1),
    { l: tr("Dividir (entero)..."), n: "División entera", p: [numField("v", "Valor", 1)], call: (x, v) => `Number.IntegerDivide(${x}, ${v.v})`, ty: I64 },
    { l: tr("Módulo..."), n: "Resto", p: [numField("v", "Valor", 2)], call: (x, v) => `Number.Mod(${x}, ${v.v})`, ty: NUM },
    { l: tr("Porcentaje..."), n: "Porcentaje", p: [numField("v", "Valor", 10)], call: (x, v) => `${x} * ${v.v} / 100`, ty: NUM },
    { l: tr("Porcentaje de..."), n: "Porcentaje de", p: [numField("v", "Valor", 100)], call: (x, v) => `${x} / ${v.v} * 100`, ty: NUM }],
  sci: [pqFn("Valor absoluto", "Valor absoluto", "Number.Abs", NUM), { l: tr("Potencia..."), n: "Potencia", p: [numField("v", "Exponente", 2)], call: (x, v) => `Number.Power(${x}, ${v.v})`, ty: NUM },
    pqFn("Raíz cuadrada", "Raíz cuadrada", "Number.Sqrt", NUM), pqFn("Exponente", "Exponente", "Number.Exp", NUM), pqFn("Logaritmo", "Logaritmo", "Number.Log10", NUM), pqFn("Logaritmo natural", "Logaritmo natural", "Number.Ln", NUM), pqFn("Factorial", "Factorial", "Number.Factorial", NUM)],
  trig: [["Seno", "Sin"], ["Coseno", "Cos"], ["Tangente", "Tan"], ["Arcoseno", "Asin"], ["Arcocoseno", "Acos"], ["Arcotangente", "Atan"]].map(([n, f]) => pqFn(n, n, "Number." + f, NUM)),
  round: [pqFn("Redondear hacia arriba", "Redondeado hacia arriba", "Number.RoundUp", I64), pqFn("Redondear hacia abajo", "Redondeado hacia abajo", "Number.RoundDown", I64),
    { l: tr("Redondear..."), n: "Redondeado", p: [numField("d", "Posiciones decimales", 0)], call: (x, v) => `Number.Round(${x}, ${v.d})`, ty: NUM }],
  info: [pqFn("Es par", "Es par", "Number.IsEven", "type logical"), pqFn("Es impar", "Es impar", "Number.IsOdd", "type logical"), pqFn("Signo", "Signo", "Number.Sign", I64)],
};
const opMenu = (mode, key) => OPS[key].map(function m(op) { return op === "-" ? "-" : op.dis ? { l: op.l, dis: true, tip: op.tip } : op.sub ? { l: op.l, sub: op.sub.map(m) } : { l: op.l, fn: () => applyOp(mode, op) }; });

async function applyOp(mode, op) {
  const cols = needCols();
  if (!cols) return;
  let v = {};
  if (op.p) { v = await form(op.l.replace("...", ""), op.p.map((p) => ({ ...p })), { check: (x) => (op.p.some((p) => p.type === "number" && !Number.isFinite(x[p.id])) ? tr("Escribe un número válido") : "") }); if (!v) return; }
  const call = op.call || ((x) => `${op.ref}(${x})`);
  if (mode === "t") {
    const fn = op.ref && !op.p ? op.ref : `each ${call("_", v)}`;
    return addStep(op.n, (P) => pqClean("text", P, mList(cols.map((c) => op.ty === TX ? pqClean("text_column", mStr(c), fn) : `{${mStr(c)}, ${fn}${op.ty ? ", " + op.ty : ""}}`))));
  }
  const taken = colNames().slice();
  return addSteps(cols.map((c) => {
    const nm = uniqName(cols.length > 1 ? `${tr(op.n)} - ${c}` : tr(op.n), taken);
    taken.push(nm);
    return [op.n, (P) => `Table.AddColumn(${P}, ${mStr(nm)}, each ${call(mFld(c), v)}${op.ty ? ", " + op.ty : ""})`];
  }));
}

/* Estadísticas: Transformar reduces the column to one value (step "Suma calculada"); Agregar columna adds a row-wise column over the selection */
const STATS = [["Suma", "List.Sum", "Suma calculada", NUM], ["Mínimo", "List.Min", "Mínimo calculado", ""], ["Máximo", "List.Max", "Máximo calculado", ""], ["Mediana", "List.Median", "Mediana calculada", NUM],
  ["Promedio", "List.Average", "Promedio calculado", NUM], ["Desviación estándar", "List.StandardDeviation", "Desviación estándar calculada", NUM],
  ["Contar valores", "List.NonNullCount", "Recuento de valores calculado", I64], ["Contar valores distintos", "List.Distinct", "Recuento de valores distintos calculado", I64]];
const statExpr = (s, list) => (s[1] === "List.Distinct" ? `List.Count(List.Distinct(${list}))` : `${s[1]}(${list})`);
function applyStat(mode, s) {
  const cols = needCols();
  if (!cols) return;
  if (mode === "t") return addStep(s[2], (P) => statExpr(s, `${P}${mFld(cols[0])}`));
  const nm = uniqName(tr(s[0]), colNames());
  return addStep(s[0], (P) => `Table.AddColumn(${P}, ${mStr(nm)}, each ${statExpr(s, mList(cols.map(mFld)))}${s[3] ? ", " + s[3] : ""})`);
}
const statMenu = (mode) => STATS.map((s) => ({ l: s[0], fn: () => applyStat(mode, s) }));
const askN = (title, label, def = 1) => form(title, [numField("n", label, def)], { check: (v) => (Number.isInteger(v.n) && v.n >= 0 ? "" : tr("Escribe un número entero")) });
const DELIMS = [[",", "Coma"], [";", "Punto y coma"], [":", "Dos puntos"], ["=", "Signo igual"], [" ", "Espacio"], ["\t", "Tabulación"], ["custom", "Personalizado"]];
const joinKinds = [["JoinKind.LeftOuter", tr("Externa izquierda (todas de la primera, coincidencias de la segunda)")], ["JoinKind.RightOuter", tr("Externa derecha (todas de la segunda, coincidencias de la primera)")], ["JoinKind.FullOuter", tr("Externa completa (todas las filas de ambas)")], ["JoinKind.Inner", "Interna (solo filas coincidentes)"], ["JoinKind.LeftAnti", tr("Anti izquierda (solo filas de la primera)")], ["JoinKind.RightAnti", tr("Anti derecha (solo filas de la segunda)")]];
const queryColsCache = {};
async function queryCols(name) {
  const q = PQ.list.find((x) => x.name === name);
  const r = await api("POST", "/api/m/run", { m: mId(name), limit: 0, queries: PQ.list.filter((x) => x.name !== PQ.cur || x.name === name).map(({ name: n, m }) => ({ name: n, m })).filter((x) => x.name !== PQ.cur) });
  return r.kind === "table" ? r.columns : (q ? [] : []);
}
const buildQuery = (steps) => buildLet(steps, mId(steps[steps.length - 1].name));
function condExpr(c, op, raw, k) {
  const x = mFld(c), numeric = isNumKey(tyKey(colNames().indexOf(c))) || k === "int" || k === "number";
  const isDate = /date/.test(k);
  let lit;
  if (isDate) { const m = String(raw).match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/) || String(raw).match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/); if (!m) throw new Error(tr("Fecha no válida (usa AAAA-MM-DD)")); lit = /^\d{4}/.test(raw) ? `#date(${+m[1]}, ${+m[2]}, ${+m[3]})` : `#date(${+m[3]}, ${+m[2]}, ${+m[1]})`; if (k !== "date") lit = lit.replace("#date(", "#datetime(").replace(")", ", 0, 0, 0)"); }
  else if (numeric && isNum(raw)) lit = mNum(raw);
  else lit = raw === "null" && !numeric ? "null" : mStr(raw);
  const textFn = { starts: "Text.StartsWith", ends: "Text.EndsWith", contains: "Text.Contains" };
  const fn = textFn[op.replace(/^n/, "")];
  return fn ? pqClean("text_compare", op.startsWith("n") ? "not " : "", fn, x, lit) : pqClean("compare", x, op, lit);
}

const A = {
  removeCols() { const c = needCols(); if (c) return addStep("Columnas quitadas", (P) => pqClean("remove", P, mCols(c))); },
  keepCols() { const c = needCols(); if (c) return addStep("Otras columnas quitadas", (P) => `Table.SelectColumns(${P}, ${mCols(c)})`); },
  async chooseCols() {
    if (!needTable()) return;
    const v = await form("Elegir columnas", [{ id: "c", label: tr("Elija las columnas que desea mantener"), type: "cols", options: colNames(), value: colNames() }], { check: (x) => (x.c.length ? "" : tr("Elige al menos una columna")) });
    if (v && v.c.length < colNames().length) return addStep("Otras columnas quitadas", (P) => `Table.SelectColumns(${P}, ${mCols(v.c)})`);
  },
  async dropTop() { const v = await askN("Quitar filas superiores", tr("Número de filas"), ""); if (v) return addStep("Filas superiores quitadas", (P) => `Table.Skip(${P}, ${v.n})`); },
  async dropBottom() { const v = await askN("Quitar filas inferiores", tr("Número de filas"), 1); if (v) return addStep("Filas inferiores quitadas", (P) => `Table.RemoveLastN(${P}, ${v.n})`); },
  async keepTop() { const v = await askN(tr("Conservar las primeras filas"), tr("Número de filas"), 100); if (v) return addStep("Se mantuvieron las primeras filas", (P) => `Table.FirstN(${P}, ${v.n})`); },
  async keepBottom() { const v = await askN(tr("Conservar las últimas filas"), tr("Número de filas"), 100); if (v) return addStep("Se mantuvieron las últimas filas", (P) => `Table.LastN(${P}, ${v.n})`); },
  async keepRange() {
    const v = await form("Conservar rango de filas", [numField("a", "Primera fila", 1), numField("n", tr("Número de filas"), 100)], { check: (x) => (x.a >= 1 && x.n >= 0 ? "" : tr("Valores no válidos")) });
    if (v) return addStep("Se mantuvo el rango de filas", (P) => `Table.Range(${P}, ${v.a - 1}, ${v.n})`);
  },
  distinct() { if (!needTable()) return; const c = PQ.selCols.filter((x) => colNames().includes(x)); return addStep("Duplicados quitados", (P) => pqClean("distinct", P, c.length ? ", " + mCols(c) : "")); },
  dropBlank() { if (needTable()) return addStep("Filas en blanco quitadas", (P) => `Table.SelectRows(${P}, each not List.IsEmpty(List.RemoveMatchingItems(Record.FieldValues(_), {"", null})))`); },
  async promote() {
    if (!needTable()) return;
    const before = curQ().m;
    await addStep("Encabezados promovidos", (P) => `Table.PromoteHeaders(${P}, [PromoteAllScalars=true])`);
    if (curQ().m !== before) await afterLoadDetect();
  },
  demote() { if (needTable()) return addStep("Encabezados degradados", (P) => `Table.DemoteHeaders(${P})`); },
  reverse() { if (needTable()) return addStep("Filas invertidas", (P) => `Table.ReverseRows(${P})`); },
  transpose() { if (needTable()) return addStep("Tabla transpuesta", (P) => `Table.Transpose(${P})`); },
  async setType(ty) {
    const c = needCols(); if (!c) return;
    const {steps} = wrapped(curQ()), last = steps.length - 1, expr = steps[last]?.expr || "";
    if (PQ.sel === last && /^Table\.TransformColumnTypes\s*\(/.test(expr)) {
      const selected = new Set(c.map(mStr)), changed = new Set();
      const replacement = expr.replace(/\{\s*("(?:[^"]|"")*")\s*,\s*(?:type\s+(?:nullable\s+)?\w+|\w+\.Type)\s*\}/g, (pair, col) => {
        if (!selected.has(col)) return pair;
        changed.add(col);
        return "{" + col + ", " + ty + "}";
      });
      if (changed.size === selected.size) {
        const append = h("button", {}, tr("Añadir un nuevo paso"));
        let add = false;
        append.onclick = () => { add = true; append.closest(".pq-dlg").querySelector("[data-ok]").click(); };
        const ok = await pqDlg("Cambiar tipo de columna", h("p", {}, tr("Ya existe una conversión de tipo para la selección. ¿Desea sustituirla o añadir un nuevo paso?")), {ok:tr("Sustituir la actual"), extra:append});
        if (!ok) return;
        if (!add) return mutate(p => { p.steps[last].expr = replacement; }, last);
      }
    }
    return addStep("Tipo cambiado", P => pqClean("type", P, mList(c.map(x => "{" + mStr(x) + ", " + ty + "}")), ""));
  },
  detect() {
    if (!needTable()) return;
    const c = [];
    colNames().forEach((n, i) => { if (PQ.selCols.length && !PQ.selCols.includes(n)) return; if (["any", "text"].includes(tyKey(i)) || !PQ.run.types[i] || PQ.run.types[i] === "any") { const t = detectType(i); if (t) c.push([n, t]); } });
    if (!c.length) { toast(tr("No se detectó ningún tipo nuevo")); return; }
    // La conversión lleva la cultura con la que se han reconocido los números o el orden día/mes; el resto no depende de ella.
    const texts = (n) => PQ.run.rows.map((r) => r[colNames().indexOf(n)]).filter((x) => typeof x === "string" && x.trim()).map((x) => x.trim());
    const groups = new Map();
    for (const x of c) {
      const [n, t] = x, v = texts(n);
      const culture = t === "type date" ? (v.some((s) => s.includes("/")) ? pqCulture() : "") : /number|Int64/.test(t) && v.length ? numberReading(v)?.culture || "" : "";
      groups.set(culture, [...(groups.get(culture) || []), x]);
    }
    // las columnas que no dependen de la cultura van en el mismo paso que las numéricas que sí (un solo «Tipo cambiado» siempre que se pueda)
    const host = [...groups.keys()].find((k) => k && !groups.get(k).every(([, t]) => t === "type date"));
    if (host && groups.has("")) { groups.set(host, c.filter((x) => groups.get("").includes(x) || groups.get(host).includes(x))); groups.delete(""); }
    const step = (L, culture) => (P) => pqClean("type", P, mList(L.map(([n, t]) => `{${mStr(n)}, ${t}}`)), culture ? ", " + mStr(culture) : "");
    return addSteps([...groups].sort(([a], [b]) => !!a - !!b).map(([culture, L], i) => [i ? "Tipo cambiado con configuración regional" : "Tipo cambiado", step(L, culture)]));
  },
  async rename(col) {
    col = col || (needCols() || [])[0];
    if (!col) return;
    const v = await form("Cambiar nombre de columna", [{ id: "n", label: tr("Nombre nuevo"), value: col }], { check: (x) => (!x.n.trim() ? "Escribe un nombre" : x.n !== col && colNames().includes(x.n) ? tr("Ya existe una columna con ese nombre") : "") });
    if (v && v.n !== col) return addStep("Columnas con nombre cambiado", (P) => pqClean("rename", P, mStr(col), mStr(v.n)));
  },
  move(where) {
    const c = needCols(); if (!c) return;
    const all = colNames(); let out;
    if (where === "start") out = c.concat(all.filter((x) => !c.includes(x)));
    else if (where === "end") out = all.filter((x) => !c.includes(x)).concat(c);
    else { out = all.slice(); const idx = out.map((x, i) => (c.includes(x) ? i : -1)).filter((i) => i >= 0); if (where === "right") idx.reverse(); for (const i of idx) { const j = where === "left" ? i - 1 : i + 1; if (j < 0 || j >= out.length || c.includes(out[j])) continue; [out[i], out[j]] = [out[j], out[i]]; } }
    return addStep("Columnas reordenadas", (P) => `Table.ReorderColumns(${P}, ${mCols(out)})`);
  },
  fill(dir) { const c = needCols(); if (c) return addStep(dir === "down" ? "Relleno hacia abajo" : "Relleno hacia arriba", (P) => pqClean("fill", P, dir === "down" ? "Down" : "Up", mCols(c))); },
  sort(asc, cols) { const c = cols || needCols(); if (c) return addStep("Filas ordenadas", (P) => `Table.Sort(${P}, ${mList(c.map((x) => `{${mStr(x)}, Order.${asc ? "Ascending" : "Descending"}}`))})`); },
  dup() { const c = needCols(); if (!c) return; const taken = colNames().slice(); return addSteps(c.map((x) => { const nn = uniqName(x + tr(" - Copia"), taken); taken.push(nn); return ["Columna duplicada", (P) => `Table.DuplicateColumn(${P}, ${mStr(x)}, ${mStr(nn)})`]; })); },
  index(start) { if (!needTable()) return; const nn = uniqName(tr("Índice"), colNames()); return addStep("Índice agregado", (P) => `Table.AddIndexColumn(${P}, ${mStr(nn)}, ${start}, 1, Int64.Type)`); },
  async indexCustom() {
    if (!needTable()) return;
    const v = await form("Agregar columna de índice", [numField("a", tr("Índice inicial"), 0), numField("s", "Incremento", 1)], { check: (x) => (Number.isFinite(x.a) && Number.isFinite(x.s) ? "" : tr("Valores no válidos")) });
    if (v) { const nn = uniqName(tr("Índice"), colNames()); return addStep("Índice agregado", (P) => `Table.AddIndexColumn(${P}, ${mStr(nn)}, ${v.a}, ${v.s}, Int64.Type)`); }
  },
  async replaceVals() {
    const c = needCols(); if (!c) return;
    const numeric = c.every((x) => isNumKey(tyKey(colNames().indexOf(x))) || ["int", "number"].includes(colKind(colNames().indexOf(x))));
    const ci = colNames().indexOf(c[0]), cv = PQ.cell && PQ.cell.col === c[0] ? (PQ.run.rows[PQ.cell.row] || [])[ci] : null;
    const pre = cv === "null" ? '"null"' : cv !== null && cv !== undefined && !iserr(cv) ? String(cv) : ""; // Desktop propone el valor de la celda seleccionada (pq2/k_replace.png)
    const fi = inp(pre, { "aria-label": tr("Valor que buscar") }), ri = inp("", { "aria-label": tr("Reemplazar con") });
    const whole = chk(tr("Coincidir con todo el contenido de la celda"), numeric), spc = chk(tr("Reemplazar con ayuda de caracteres especiales"));
    const ins = sel([["", tr("Insertar carácter especial")], ["#(tab)", "Tabulación"], ["#(cr)", tr("Retorno de carro")], ["#(lf)", tr("Avance de línea")], ["#(cr)#(lf)", tr("Retorno de carro y avance de línea")]], "");
    ins.disabled = true; spc.box.addEventListener("change", () => (ins.disabled = !spc.box.checked));
    let last = fi; fi.addEventListener("focus", () => (last = fi)); ri.addEventListener("focus", () => (last = ri));
    ins.addEventListener("change", () => { if (ins.value) { last.value += ins.value; ins.value = ""; } });
    const body = h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, tr("Reemplace un valor con otro de las columnas seleccionadas.")), frow(tr("Valor que buscar"), fi), frow(tr("Reemplazar con"), ri), h("p", { class: "muted" }, 'Escribe null para un valor nulo o "null" para el texto.'), advFold("Opciones avanzadas", whole, spc, ins));
    if (pre) setTimeout(() => ri.focus(), 20);
    const v = await pqDlg(tr("Reemplazar los valores"), body, { wide: true, onok: () => ({ f: fi.value, r: ri.value, w: whole.box.checked, s: spc.box.checked }) });
    if (!v) return;
    const dec = (x) => (v.s ? x.replace(/#\(tab\)/g, "\t").replace(/#\(cr\)/g, "\r").replace(/#\(lf\)/g, "\n") : x);
    const isNull = (x) => x.trim() === "null";
    const canBeNumber = (x) => x === "" || isNull(x) || isNum(x);
    const num = numeric && canBeNumber(v.f) && canBeNumber(v.r);
    const literal = (x, blank) => isNull(x) || (blank && x === "") ? "null"
      : num ? mNum(x) : mStr(x === '"null"' ? "null" : dec(x));
    const f = literal(v.f, true), r = literal(v.r, num);
    return addStep("Valor reemplazado", (P) => pqClean("replace", P, f, r, v.w || f === "null" || r === "null" ? "Replacer.ReplaceValue" : "Replacer.ReplaceText", mCols(c)));
  },
  async replaceErrors() {
    const c = needCols(); if (!c) return;
    const v = await form("Reemplazar errores", [{ id: "v", label: tr("Valor"), hint: tr("Escribe null para dejar vacío") }]);
    if (v) return addStep("Errores reemplazados", (P) => `Table.ReplaceErrorValues(${P}, ${mList(c.map((x) => `{${mStr(x)}, ${mLit(v.v)}}`))})`);
  },
  async splitDelim() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const v = await form("Dividir columna por delimitador", [{ id: "d", label: tr("Seleccione o escriba el delimitador"), type: "select", options: DELIMS, value: "," }, { id: "x", label: tr("Delimitador personalizado") }], { check: (x) => (x.d === "custom" && !x.x ? tr("Escribe el delimitador") : "") });
    if (!v) return;
    const d = v.d === "custom" ? v.x : v.d;
    const n = Math.max(2, ...PQ.run.rows.map((r) => (typeof r[i] === "string" ? r[i].split(d).length : 1)));
    const names = Array.from({ length: n }, (_, k) => `${col}.${k + 1}`);
    return addStep("Columna dividida por delimitador", (P) => pqClean("split", P, mStr(col), pqClean("delimiter", mStr(d)), mCols(names)));
  },
  async splitLen() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const v = await askN("Dividir columna por número de caracteres", tr("Número de caracteres"), 1);
    if (!v || v.n < 1) return;
    const n = Math.max(2, ...PQ.run.rows.map((r) => Math.ceil(String(r[i] ?? "").length / v.n)));
    return addStep("Columna dividida por posiciones", (P) => `Table.SplitColumn(${P}, ${mStr(col)}, Splitter.SplitTextByRepeatedLengths(${v.n}), ${mCols(Array.from({ length: n }, (_, k) => `${col}.${k + 1}`))})`);
  },
  async combineCols() {
    const c = needCols(2); if (!c) return;
    const v = await form(tr("Combinar columnas"), [{ id: "d", label: tr("Separador"), type: "select", options: [["", "Ninguno"], ...DELIMS], value: "" }, { id: "x", label: tr("Separador personalizado") }, { id: "n", label: tr("Nuevo nombre de columna"), value: "Combinado" }], { check: (x) => (!x.n.trim() ? "Escribe un nombre" : "") });
    if (!v) return;
    const d = v.d === "custom" ? v.x : v.d;
    return addStep("Columnas combinadas", (P) => `Table.CombineColumns(Table.TransformColumnTypes(${P}, ${mList(c.map((x) => `{${mStr(x)}, type text}`))}), ${mCols(c)}, Combiner.CombineTextByDelimiter(${mStr(d)}, QuoteStyle.None), ${mStr(v.n)})`);
  },
  async pivot() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col), vals = colNames().filter((x) => x !== col);
    if (!vals.length) { toast(tr("Hace falta otra columna con los valores"), true); return; }
    const v = await form("Columna dinamizada", [{ id: "v", label: tr("Columna de valores"), type: "select", options: vals, value: vals[vals.length - 1] }, { id: "a", label: tr("Función de agregación de valores"), type: "select", options: [["List.Sum", "Suma"], ["List.Count", tr("Recuento (no en blanco)")], ["List.Min", "Mínimo"], ["List.Max", "Máximo"], ["List.Average", "Promedio"]], value: "List.Sum" }], { intro: `Usa los nombres de «${col}» como encabezados de columna nuevos.` });
    if (!v) return;
    return addStep("Columna dinamizada", (P) => {
      const src = tyKey(i) === "text" ? P : `Table.TransformColumnTypes(${P}, {{${mStr(col)}, type text}})`;
      return `Table.Pivot(${src}, List.Distinct(${src}${mFld(col)}), ${mStr(col)}, ${mStr(v.v)}, ${v.a})`;
    });
  },
  unpivot(mode) {
    const c = needCols(); if (!c) return;
    if (mode === "other") return addStep("Otras columnas sin dinamizar", (P) => `Table.UnpivotOtherColumns(${P}, ${mCols(c)}, ${mStr(tr("Atributo"))}, ${mStr(tr("Valor"))})`);
    return addStep("Columnas sin dinamizar", (P) => `Table.Unpivot(${P}, ${mCols(c)}, ${mStr(tr("Atributo"))}, ${mStr(tr("Valor"))})`);
  },
  async group() {
    if (!needTable()) return;
    const names = colNames(), keys = PQ.selCols.length ? PQ.selCols.slice() : [names[0]];
    const AG = [["sum", "Suma"], ["avg", "Promedio"], ["median", "Mediana"], ["min", "Mín."], ["max", "Máx."], ["count", "Recuento de filas"], ["countd", "Contar filas distintas"], ["all", "Todas las filas"]]; // medido en Desktop 2.158 (pq2/g_ops.png)
    const kRows = h("div", { class: "pq-grows" }), aRows = h("div", { class: "pq-grows" });
    const optc = names.map((n) => [n, n]);
    const addKey = (v) => { const s = sel(optc, v), r = h("div", { class: "pq-grow" }, s, h("button", { class: "ghost", title: tr("Quitar"), onclick: () => r.remove() }, ico("qx", 11))); r.get = () => s.value; kRows.append(r); };
    const addAgg = (nm, op, col) => {
      const n = inp(nm, { placeholder: tr("Nombre de columna nueva") }), o = sel(AG, op), c = sel(optc, col || names[names.length - 1]);
      const upd = () => { c.disabled = ["count", "countd", "all"].includes(o.value); }; o.addEventListener("change", upd); upd();
      const r = h("div", { class: "pq-grow" }, n, o, c, h("button", { class: "ghost", title: tr("Quitar"), onclick: () => r.remove() }, ico("qx", 11)));
      r.get = () => ({ n: n.value.trim(), o: o.value, c: c.value }); aRows.append(r);
    };
    keys.forEach(addKey); addAgg("Recuento", "count");
    const intro = h("p", { class: "muted pq-intro" }), adv = h("input", { type: "radio", name: "pqgm", value: "a" }), bas = h("input", { type: "radio", name: "pqgm", value: "b", checked: true });
    const body = h("div", { class: "pq-form basic" }, intro, h("div", { class: "pq-radios" }, h("label", {}, bas, tr(" Básico ")), h("label", {}, adv, " Avanzado")),
      kRows, h("button", { class: "pq-addbtn", onclick: () => addKey(names[0]) }, tr("Agregar agrupación")),
      h("div", { class: "pq-glabels" }, h("span", {}, tr("Nuevo nombre de columna")), h("span", {}, tr("Operación")), h("span", {}, tr("Columna"))), aRows, h("button", { class: "pq-addbtn", onclick: () => addAgg("", "sum") }, tr("Agregar agregación")));
    const mode = () => { const b2 = bas.checked; body.classList.toggle("basic", b2); intro.textContent = b2 ? tr("Especifique la columna por la que quiera realizar la agrupación y la salida deseada.") : tr("Especifique las columnas por las que quiera realizar la agrupación y una o más salidas."); };
    bas.addEventListener("change", mode); adv.addEventListener("change", mode); mode();
    const r = await pqDlg("Agrupar por", body, { wide: true, onok: () => {
      const bs = bas.checked, ks = [...kRows.children].slice(0, bs ? 1 : 99).map((x) => x.get()), ag = [...aRows.children].slice(0, bs ? 1 : 99).map((x) => x.get());
      if (!ks.length || !ag.length) throw new Error(tr("Hace falta al menos una agrupación y una agregación"));
      if (ag.some((a) => !a.n)) throw new Error(tr("Cada agregación necesita un nombre"));
      if (new Set(ag.map((a) => a.n)).size !== ag.length || ag.some((a) => ks.includes(a.n))) throw new Error(tr("Los nombres de las columnas nuevas deben ser distintos"));
      return { ks: [...new Set(ks)], ag };
    } });
    if (!r) return;
    const spec = (a) => {
      const x = mFld(a.c), k = colKind(names.indexOf(a.c));
      return { count: ["each Table.RowCount(_)", "Int64.Type"], countd: ["each Table.RowCount(Table.Distinct(_))", "Int64.Type"], all: ["each _", "type table"], sum: [`each List.Sum(${x})`, "type nullable number"], avg: [`each List.Average(${x})`, "type nullable number"], median: [`each List.Median(${x})`, "type nullable number"], min: [`each List.Min(${x})`, tyOfKind(k)], max: [`each List.Max(${x})`, tyOfKind(k)] }[a.o];
    };
    return addStep("Filas agrupadas", (P) => `Table.Group(${P}, ${mCols(r.ks)}, ${mList(r.ag.map((a) => { const [f, t] = spec(a); return `{${mStr(a.n)}, ${f}, ${t}}`; }))})`);
  },
  async custom() {
    if (!needTable()) return;
    const name = inp(uniqName(tr("Personalizado"), colNames())), expr = h("textarea", { rows: 6, spellcheck: false, placeholder: tr("Ejemplo: [Cantidad] * 2") });
    const list = h("select", { size: 8, class: "pq-collist" }, colNames().map((c) => h("option", { value: c }, c)));
    const ins = () => { if (list.value) AC.replace(expr, expr.selectionStart, expr.selectionEnd, mFld(list.value)); expr.focus(); check(); };
    list.addEventListener("dblclick", ins);
    const validate = async (e) => {
      const result = await api("POST", "/api/m/parse", { m: "each " + e });
      if (result.error) throw new Error(result.error);
    };
    const syn = h("div", { class: "pq-syn ok", role: "status" }, ico("qcheck", 16), tr("No se han detectado errores de sintaxis.")); let tm = 0, seq = 0;
    const check = () => { clearTimeout(tm); tm = setTimeout(async () => {
      const mine = ++seq, e = expr.value.trim().replace(/^=\s*/, "").replace(/\s*\n\s*/g, " ");
      let msg = "";
      if (e) { try { await validate(e); } catch (er) { msg = er.message || String(er); } }
      if (mine !== seq) return;
      syn.className = "pq-syn " + (msg ? "bad" : "ok"); syn.replaceChildren(ico(msg ? "qwarn" : "qcheck", 16), msg || tr("No se han detectado errores de sintaxis."));
    }, 250); };
    expr.addEventListener("input", check); mSuggest(expr);
    const body = h("div", { class: "pq-cust" }, h("div", {}, h("p", { class: "muted pq-intro" }, tr("Agregue una columna que se calcula a partir de otras columnas.")), frow(tr("Nuevo nombre de columna"), name), h("div", { class: "fl" }, tr("Fórmula de columna personalizada")), h("div", { class: "pq-eq" }, h("span", {}, "="), expr), h("small", { class: "muted" }, tr("Información sobre fórmulas de Binam Queries")), syn),
      h("div", {}, h("div", { class: "fl" }, tr("Columnas disponibles")), list, h("button", { onclick: ins }, "<< Insertar")));
    const r = await pqDlg("Columna personalizada", body, { wide: true, onok: async () => { if (!name.value.trim()) throw new Error(tr("Escribe un nombre de columna")); if (colNames().includes(name.value.trim())) throw new Error(tr("Ya existe una columna con ese nombre")); if (!expr.value.trim()) throw new Error(tr("Escribe una fórmula")); await validate(expr.value.trim().replace(/^=\s*/, "")); return { n: name.value.trim(), e: expr.value.trim().replace(/^=\s*/, "") }; } });
    if (r) return addStep("Personalizada agregada", (P) => `Table.AddColumn(${P}, ${mStr(r.n)}, each ${r.e.replace(/\s*\n\s*/g, " ")})`);
  },
  async cond() {
    if (!needTable()) return;
    const names = colNames(), OP = [["=", "es igual a"], ["<>", tr("no es igual a")], ["starts", tr("comienza por")], ["ends", tr("termina con")], ["contains", "contiene"], [">", tr("es mayor que")], [">=", tr("es mayor o igual que")], ["<", tr("es menor que")], ["<=", tr("es menor o igual que")]];
    const name = inp(uniqName(tr("Condicional"), names)), rows = h("div", { class: "pq-grows" }), els = inp("", { placeholder: tr("Valor") });
    const add = () => { const c = sel(names.map((n) => [n, n]), PQ.selCols[0] || names[0]), o = sel(OP, "="), v = inp("", { placeholder: tr("Valor") }), t = inp("", { placeholder: tr("Resultado") });
      const r = h("div", { class: "pq-grow cond" }, h("span", {}, rows.children.length ? tr("Si no, si") : "Si"), c, o, v, h("span", {}, "entonces"), t, h("button", { class: "ghost", title: tr("Quitar"), onclick: () => r.remove() }, ico("qx", 11))); r.get = () => ({ c: c.value, o: o.value, v: v.value, t: t.value }); rows.append(r); };
    add();
    const body = h("div", { class: "pq-form" }, frow(tr("Nombre de columna nueva"), name), rows, h("button", { class: "ghost link", onclick: add }, tr("+ Agregar cláusula")), frow(tr("De lo contrario"), els));
    const r = await pqDlg("Agregar columna condicional", body, { wide: true, onok: () => {
      if (!name.value.trim()) throw new Error("Escribe un nombre");
      if (names.includes(name.value.trim())) throw new Error(tr("Ya existe una columna con ese nombre"));
      const cl = [...rows.children].map((x) => x.get());
      if (cl.some((c) => c.v === "" && !["=", "<>"].includes(c.o))) throw new Error(tr("Cada cláusula necesita un valor de comparación"));
      const parts = cl.map((c) => `if ${condExpr(c.c, c.o, c.v, colKind(names.indexOf(c.c)))} then ${mLit(c.t)}`);
      const outs = cl.map((c) => c.t).concat([els.value]);
      const ty = outs.every((x) => isNum(x) || x === "null" || x === "") && outs.some(isNum) ? (outs.every((x) => !/[.,]/.test(x)) ? "Int64.Type" : "type number") : "type text";
      return { n: name.value.trim(), e: parts.join(" else ") + " else " + (els.value === "" ? "null" : mLit(els.value)), ty };
    } });
    if (r) return addStep("Columna condicional agregada", (P) => `Table.AddColumn(${P}, ${mStr(r.n)}, each ${r.e}, ${r.ty})`);
  },
  async merge(asNew) {
    if (!needTable()) return;
    const qs = PQ.list.filter((q) => q.name !== PQ.cur && !isParam(q.m));
    if (!qs.length) { toast(tr("No hay otras consultas que combinar"), true); return; }
    /* Desktop (pq2/l_merge_dlg.png): dos cuadrículas de vista previa, clic en la columna (Ctrl = varias) para elegir las columnas coincidentes */
    const sel1 = PQ.selCols.filter((c) => colNames().includes(c)).slice(), sel2 = [];
    let run2 = null;
    const grid = (cols, rows, picked, types, kinds) => {
      const num = (i) => /Int|number|Currency|Percentage/.test((types || [])[i] || "");
      const t = h("table", {}, h("thead", {}, h("tr", {}, cols.map((c) => h("th", { class: picked.includes(c) ? "sel" : "", "data-c": c, title: tr("Haga clic en una columna para seleccionarla") }, c)))),
        h("tbody", {}, rows.slice(0, 10).map((r) => h("tr", {}, r.map((v, i) => h("td", { class: (picked.includes(cols[i]) ? "sel " : "") + (num(i) ? "num" : ""), style: num(i) ? "text-align:right;font-style:italic" : "" }, v === null ? "null" : iserr(v) ? "Error" : showCell(v, kinds?.[i])))))));
      return t;
    };
    const g1 = h("div", { class: "pq-mgrid", "data-g": "1" }), g2 = h("div", { class: "pq-mgrid", "data-g": "2", style: "display:none" }), none = h("div", { class: "pq-mnone" }, tr("No hay ninguna versión preliminar disponible"));
    const t2 = sel([["", ""], ...qs.map((q) => [q.name, q.name])], ""), kind = sel(joinKinds, "JoinKind.LeftOuter");
    const fz = chk(tr("Use las coincidencias aproximadas para comparar la combinación.")), thr = inp("", { "aria-label": tr("Umbral de similitud (opcional)"), placeholder: "0,80" }), maxm = inp("", { "aria-label": tr("Número máximo de coincidencias (opcional)") });
    const ign = chk(tr("Ignorar mayúsculas y minúsculas"), true), parts = chk(tr("Coincidir mediante combinación de partes de texto"));
    const fold = advFold(tr("Opciones de coincidencia aproximada"), frow(tr("Umbral de similitud (opcional)"), thr), ign, parts, frow(tr("Número máximo de coincidencias (opcional)"), maxm));
    const matches = h("div", {role:"status", class:"pq-matches"});
    let generation = 0;
    let okb = null;
    const valid = () => !!t2.value && sel1.length > 0 && sel1.length === sel2.length;
    const paint = () => { g1.replaceChildren(grid(PQ.run.columns, PQ.run.rows, sel1, PQ.run.types, PQ.run.kinds)); if (run2) g2.replaceChildren(grid(run2.columns, run2.rows, sel2, run2.types, run2.kinds)); g2.style.display = run2 ? "" : "none"; none.style.display = run2 ? "none" : ""; if (okb) okb.disabled = !valid();
      const id = ++generation;
      matches.textContent = "";
      if (valid() && run2 && !fz.box.checked) {
        // A nested inner join keeps each matching left row once, even for duplicate keys.
        const right = kind.value.startsWith("JoinKind.Right"), anti = kind.value.endsWith("Anti");
        const total = right ? run2.total : PQ.run.total, name = uniqName(tr("Coincidencias"), right ? run2.columns : colNames());
        const leftKeys = [selStepId(), mCols(sel1)], rightKeys = [mId(t2.value), mCols(sel2)];
        const args = right ? rightKeys.concat(leftKeys) : leftKeys.concat(rightKeys);
        const expr = "Table.NestedJoin(" + [...args, mStr(name), "JoinKind.Inner"].join(", ") + ")";
        evalOnStep(expr, 0).then(result => {
          if (id !== generation) return;
          const prefix = anti ? "devuelve " + (total - result.total) : tr("coincide con ") + result.total;
          matches.textContent = tr("La selección ") + prefix + tr(" de ") + total + tr(" filas de la ") + (right ? "segunda" : "primera") + " tabla.";
        }).catch(() => { if (id === generation) matches.textContent = tr("No se pudo calcular la coincidencia."); });
      }
    };
    fz.box.addEventListener("change", paint);
    kind.addEventListener("change", paint);
    const pick = (list, c, e) => { const k = list.indexOf(c); if (e.ctrlKey || e.metaKey || e.shiftKey) { if (k >= 0) list.splice(k, 1); else list.push(c); } else list.splice(0, list.length, ...(k >= 0 && list.length === 1 ? [] : [c])); paint(); };
    g1.addEventListener("click", (e) => { const th = e.target.closest("th[data-c]"); if (th) pick(sel1, th.dataset.c, e); });
    g2.addEventListener("click", (e) => { const th = e.target.closest("th[data-c]"); if (th) pick(sel2, th.dataset.c, e); });
    const load = async () => {
      sel2.length = 0; run2 = null; paint();
      const id = generation;
      if (t2.value) { try { const r = await api("POST", "/api/m/run", { m: mId(t2.value), limit: 10, queries: others() }); if (id !== generation) return; if (r.kind === "table") run2 = r; } catch (e) { if (id !== generation) return; run2 = null; } }
      paint();
    };
    t2.addEventListener("change", load);
    const refreshBtn = h("button", { class: "ghost", title: tr("Actualizar"), "aria-label": tr("Actualizar"), style: "position:absolute;right:0;top:-4px", onclick: load }, "↻");
    const body = h("div", { class: "pq-form pq-merge" }, h("p", { class: "muted pq-intro" }, tr("Seleccione una tabla y las columnas coincidentes para crear una tabla combinada.")),
      h("div", { style: "position:relative" }, h("div", { class: "fl" }, tr("Tabla")), refreshBtn), g1, t2, g2, none, matches, frow(tr("Tipo de combinación"), kind), fz, fold);
    const pr = pqDlg(asNew ? "Combinar como nuevas" : "Combinar", body, { wide: true, onok: () => { if (!valid()) throw new Error(tr("Seleccione la misma cantidad de columnas coincidentes en ambas tablas")); return { t: t2.value, a: sel1.slice(), b: sel2.slice(), kind: kind.value, fuzzy: fz.box.checked, thr: thr.value.trim(), max: maxm.value.trim(), ign: ign.box.checked, parts: parts.box.checked }; } });
    okb = document.querySelector(".pq-dlg [data-ok]"); paint();
    const r = await pr;
    if (!r) return;
    const opts = r.fuzzy ? ", [" + [`IgnoreCase=${r.ign}`, `IgnoreSpace=${r.parts ? "false" : "true"}`].concat(r.thr ? [`Threshold=${mNum(r.thr)}`] : [], r.max ? [`NumberOfMatches=${mNum(r.max)}`] : []).join(", ") + "]" : "";
    const join = (P) => `Table.${r.fuzzy ? "FuzzyNestedJoin" : "NestedJoin"}(${P}, ${mCols(r.a)}, ${mId(r.t)}, ${mCols(r.b)}, ${mStr(r.t)}, ${r.kind}${opts})`;
    if (!asNew) return addStep("Consultas combinadas", join);
    return newQuery(tr("Combinar1"), buildQuery([{ name: "Origen", expr: join(mId(PQ.cur)) }]), curQ().group);
  },
  async append(asNew) {
    if (!needTable()) return;
    const qs = PQ.list.filter((q) => q.name !== PQ.cur && !isParam(q.m));
    if (!qs.length) { toast(tr("No hay otras consultas que anexar"), true); return; }
    const list = checkList(qs.map((q) => q.name), []);
    const two = h("input", {type:"radio", name:"append-mode", value:"two", checked:true});
    const many = h("input", {type:"radio", name:"append-mode", value:"many"});
    const mode = h("div", {}, h("label", {}, two, "Dos tablas"), h("label", {}, many, tr("Tres o más tablas")));
    const second = sel(qs.map(q => [q.name,q.name]), qs[0].name);
    const toggle = () => { list.el.style.display = two.checked ? "none" : ""; second.style.display = two.checked ? "" : "none"; };
    mode.addEventListener("change", toggle); toggle();
    const body = h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, tr("Selecciona las tablas que se anexarán a «{0}».", PQ.cur)), mode, second, list.el);
    const r = await pqDlg(asNew ? "Anexar como nuevas" : "Anexar", body, { onok: () => { const g = two.checked ? [second.value] : list.get(); if (!g.length) throw new Error(tr("Elige al menos una tabla")); return g; } });
    if (!r) return;
    if (!asNew) return addStep("Consultas anexadas", (P) => `Table.Combine({${[P, ...r.map(mId)].join(", ")}})`);
    return newQuery(tr("Anexar1"), buildQuery([{ name: "Origen", expr: `Table.Combine({${[mId(PQ.cur), ...r.map(mId)].join(", ")}})` }]), curQ().group);
  },
  async filterDlg(col, preset) {
    const i = colNames().indexOf(col), k = colKind(i), ty = tyKey(i), isD = /date/.test(k) || /date/.test(ty), isN = isNumKey(ty) || k === "int" || k === "number";
    const OPT = isD || isN ? [["=", "es igual a"], ["<>", tr("no es igual a")], [">", isD ? "es posterior a" : tr("es mayor que")], [">=", isD ? "es posterior o igual a" : tr("es mayor o igual que")], ["<", isD ? "es anterior a" : tr("es menor que")], ["<=", isD ? "es anterior o igual a" : tr("es menor o igual que")]]
      : [["=", "es igual a"], ["<>", tr("no es igual a")], ["starts", tr("comienza por")], ["nstarts", tr("no comienza por")], ["ends", tr("termina con")], ["nends", tr("no termina con")], ["contains", "contiene"], ["ncontains", tr("no contiene")]];
    const o1 = sel(OPT, preset || "="), v1 = inp(""), o2 = sel(OPT, "="), v2 = inp(""), lg = sel([["and", "Y"], ["or", "O"]], "and");
    const body = h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, `Mostrar filas donde «${col}»`), h("div", { class: "pq-grow" }, o1, v1), h("div", { class: "pq-grow" }, lg), h("div", { class: "pq-grow" }, o2, v2),
      isD ? h("small", { class: "muted" }, tr("Las fechas se escriben como AAAA-MM-DD.")) : null);
    const r = await pqDlg(isD ? "Filtrar filas (fecha)" : isN ? tr("Filtrar filas (número)") : "Filtrar filas (texto)", body, { onok: () => { if (v1.value === "" && !["=", "<>"].includes(o1.value)) throw new Error("Escribe un valor"); const e = [condExpr(col, o1.value, v1.value, k)]; if (v2.value !== "") e.push(condExpr(col, o2.value, v2.value, k)); return e.length > 1 ? `(${e.join(` ${lg.value} `)})` : e[0]; } });
    if (r) return addStep("Filas filtradas", (P) => pqClean("filter", P, r));
  },
  filterValues(col, inc, exc) {
    const x = mFld(col), lit = (v) => (v === null ? "null" : typeof v === "number" ? String(v) : typeof v === "boolean" ? String(v) : mStr(v));
    const i = colNames().indexOf(col), k = colKind(i), date = (v) => { const m = String(v).match(/^(\d{4})-(\d\d)-(\d\d)$/); return m && k === "date" ? `#date(${+m[1]}, ${+m[2]}, ${+m[3]})` : lit(v); };
    const l = (v) => (typeof v === "string" && k === "date" ? date(v) : lit(v));
    const useExc = exc.length && exc.length < inc.length;
    const e = useExc ? exc.map((v) => `${x} <> ${l(v)}`).join(" and ") : inc.length > 24 ? `List.Contains(${mList(inc.map(l))}, ${x})` : inc.map((v) => `${x} = ${l(v)}`).join(" or ");
    return addStep("Filas filtradas", (P) => pqClean("filter", P, `(${e})`));
  },
  removeEmptyOf(col) { return addStep("Filas filtradas", (P) => pqClean("remove_blank", P, mFld(col))); },
};

/* ================= more transformations (Desktop parity) ================= */
/* evaluate an M expression against the selected step (the expression may mention the step by name) */
async function evalOnStep(expr, limit = 1000) {
  const q = curQ(), p = wrapped(q), idx = Math.min(PQ.sel, p.steps.length - 1);
  return api("POST", "/api/m/run", { m: buildLet(p.steps.slice(0, idx + 1), expr), limit, queries: others() });
}
const selStepId = () => mId(wrapped(curQ()).steps[Math.min(PQ.sel, wrapped(curQ()).steps.length - 1)].name);
/* type guessed for the pieces a split creates, from the previewed values (Desktop adds a «Tipo cambiado» step after splitting) */
function pieceType(vals) {
  const v = vals.filter((x) => x !== "" && x != null);
  if (!v.length) return "type text";
  if (v.every((x) => /^-?\d+$/.test(x.trim()) && x.trim().length < 16)) return "Int64.Type";
  if (v.every((x) => /^-?\d+([.]\d+)?$/.test(x.trim()))) return "type number";
  return "type text";
}
function splitSteps(col, splitter, parts, o = {}) {
  const i = colNames().indexOf(col), names = Array.from({ length: parts.length }, (_, k) => `${col}.${k + 1}`);
  const types = parts.map((vals) => pieceType(vals));
  return addSteps([[o.by ? tr("Columna dividida por {0}", tr(o.by)) : "Columna dividida por delimitador", (P) => pqClean("split", P, mStr(col), splitter, mCols(names))],
    ["Tipo cambiado", (P) => `Table.TransformColumnTypes(${P}, ${mList(names.map((n, k) => `{${mStr(n)}, ${types[k]}}`))})`]]);
}
/* pieces of every previewed value, transposed to columns */
function pieces(i, fn, min = 2) {
  const rows = PQ.run.rows.map((r) => (typeof r[i] === "string" ? fn(r[i]) : []));
  const n = Math.max(min, ...rows.map((x) => x.length));
  return Array.from({ length: n }, (_, k) => rows.map((x) => x[k] ?? ""));
}
const dval = (v) => (v.d === "custom" ? v.x : v.d);
const escRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const EXTRA = {
  async splitDelim() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const cnt = {}; PQ.run.rows.forEach((r) => { if (typeof r[i] === "string") for (const ch of r[i]) if (/[^\p{L}\p{N}]/u.test(ch)) cnt[ch] = (cnt[ch] || 0) + 1; });
    const det = Object.keys(cnt).sort((a, b) => cnt[b] - cnt[a])[0], known = DELIMS.some(([k]) => k === det); // Desktop propone el delimitador que detecta (pq2/h_split.png)
    const dsel = sel(DELIMS.map(([k, l]) => [k, k === "custom" ? "--Personalizado--" : l]), det && !known ? "custom" : det || ","), dtxt = inp(det && !known ? det : det || ",", { "aria-label": tr("Delimitador") });
    if (dsel.value !== "custom") dtxt.value = dsel.value;
    dsel.addEventListener("change", () => { if (dsel.value !== "custom") dtxt.value = dsel.value; else { dtxt.value = ""; dtxt.focus(); } });
    dtxt.addEventListener("input", () => { const k = DELIMS.find(([kk]) => kk !== "custom" && kk === dtxt.value); dsel.value = k ? k[0] : "custom"; });
    const mode = radioGroup("pqsd", [["left", "Delimitador situado más a la izquierda"], ["right", "Delimitador situado más a la derecha"], ["each", "Cada aparición del delimitador"]], "each", () => { ncols.disabled = mode.get() !== "each" || as.get() === "rows"; });
    const as = radioGroup("pqsa", [["cols", "Columnas"], ["rows", "Filas"]], "cols", () => (ncols.disabled = mode.get() !== "each" || as.get() === "rows"));
    const ncols = inp("", { type: "number", min: 1, "aria-label": tr("Número de columnas") });
    const quote = sel([['"', '"'], ["", "(ninguno)"]], '"');
    const spc = chk(tr("Dividir con caracteres especiales")), ins = sel([["", tr("Insertar carácter especial")], ["#(tab)", "Tabulación"], ["#(cr)", tr("Retorno de carro")], ["#(lf)", tr("Avance de línea")], ["#(cr)#(lf)", tr("Retorno de carro y avance de línea")], ["#(00A0)", tr("Espacio de no separación")]], "");
    ins.disabled = true; ins.setAttribute("aria-label", tr("Insertar carácter especial"));
    spc.box.addEventListener("change", () => (ins.disabled = !spc.box.checked));
    ins.addEventListener("change", () => { if (ins.value) { dtxt.value += ins.value; ins.value = ""; dsel.value = "custom"; } });
    const body = h("div", { class: "pq-form pq-splitd" }, h("p", { class: "muted pq-intro" }, tr("Especifique el delimitador utilizado para dividir la columna de texto.")),
      frow(tr("Seleccione o escriba el delimitador"), dsel), dtxt, h("div", { class: "fl" }, "Dividir en"), mode.el,
      advFold("Opciones avanzadas", h("div", { class: "fl" }, "Dividir en"), as.el, frow(tr("Número de columnas en las que se divide"), ncols), frow(tr("Carácter de comillas"), quote), spc, ins));
    const r = await pqDlg("Dividir columna por delimitador", body, { wide: true, onok: () => {
      let d = dtxt.value; const special = spc.box.checked;
      if (!d) throw new Error(tr("Escribe el delimitador"));
      if (ncols.value !== "" && !(Number.isInteger(+ncols.value) && +ncols.value >= 1)) throw new Error(tr("El número de columnas debe ser un entero positivo"));
      return { d, special, m: mode.get(), t: as.get(), n: ncols.value === "" ? 0 : +ncols.value, q: quote.value };
    } });
    if (!r) return;
    const lit = (s) => (r.special ? '"' + s.replace(/"/g, '""') + '"' : mStr(s)), qs = r.q ? "QuoteStyle.Csv" : "QuoteStyle.None";
    const d = r.special ? r.d.replace(/#\(tab\)/g, "\t").replace(/#\(cr\)/g, "\r").replace(/#\(lf\)/g, "\n").replace(/#\(00A0\)/g, " ") : r.d;
    if (r.t === "rows") return addStep("Columna dividida por delimitador", (P) => `Table.ExpandListColumn(Table.TransformColumns(${P}, {{${mStr(col)}, Splitter.SplitTextByDelimiter(${lit(r.d)}, ${qs})}}), ${mStr(col)})`);
    const fn = r.m === "each" ? (s) => s.split(d) : r.m === "left" ? (s) => { const k = s.indexOf(d); return k < 0 ? [s] : [s.slice(0, k), s.slice(k + d.length)]; } : (s) => { const k = s.lastIndexOf(d); return k < 0 ? [s] : [s.slice(0, k), s.slice(k + d.length)]; };
    const sp = r.m === "each" ? `Splitter.SplitTextByDelimiter(${lit(r.d)}, ${qs})` : `Splitter.SplitTextByEachDelimiter({${lit(r.d)}}, ${qs}, ${r.m === "right"})`;
    let parts = pieces(i, fn);
    if (r.m === "each" && r.n) parts = r.n <= parts.length ? parts.slice(0, r.n) : parts.concat(Array.from({ length: r.n - parts.length }, () => PQ.run.rows.map(() => "")));
    return splitSteps(col, sp, parts);
  },
  async splitLen() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const v = await form("Dividir columna por número de caracteres", [numField("n", tr("Número de caracteres"), 1), { id: "m", label: tr("Dividir"), type: "select", options: [["rep", "Repetidamente"], ["left", "Una vez, lo más a la izquierda posible"], ["right", "Una vez, lo más a la derecha posible"]], value: "rep" }],
      { check: (x) => (Number.isInteger(x.n) && x.n >= 1 ? "" : tr("Escribe un número entero positivo")) });
    if (!v) return;
    const n = v.n;
    if (v.m === "rep") return splitSteps(col, `Splitter.SplitTextByRepeatedLengths(${n})`, pieces(i, (s) => s.match(new RegExp(`.{1,${n}}`, "gs")) || [""]), { by: "posiciones" });
    return splitSteps(col, `Splitter.SplitTextByLengths({${n}}, ${v.m === "right"})`, pieces(i, (s) => (v.m === "left" ? [s.slice(0, n), s.slice(n)] : [s.slice(0, Math.max(0, s.length - n)), s.slice(Math.max(0, s.length - n))])), { by: "posiciones" });
  },
  async splitPos() {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const v = await form("Dividir columna por posiciones", [{ id: "p", label: tr("Posiciones"), hint: tr("Lista separada por comas, p. ej. 0,3,6 (la primera debe ser 0)"), value: "0,3" }],
      { check: (x) => { const a = x.p.split(",").map((t) => t.trim()); return a.every((t) => /^\d+$/.test(t)) && +a[0] === 0 && a.every((t, k) => !k || +t > +a[k - 1]) ? "" : tr("Las posiciones deben ser enteros crecientes que empiecen por 0"); } });
    if (!v) return;
    const pos = v.p.split(",").map((t) => +t.trim());
    return splitSteps(col, `Splitter.SplitTextByPositions(${mList(pos.map(String))})`, pieces(i, (s) => pos.map((p, k) => s.slice(p, pos[k + 1] ?? s.length)), pos.length), { by: "posiciones" });
  },
  splitTrans(kind) {
    const c = needCols(); if (!c) return;
    const col = c[0], i = colNames().indexOf(col);
    const LO = "a-z", UP = "A-Z", DG = "0-9";
    const defs = { lu: [`{"a".."z"}, {"A".."Z"}`, `[${LO}]`, `[${UP}]`], ul: [`{"A".."Z"}, {"a".."z"}`, `[${UP}]`, `[${LO}]`],
      dn: [`{"0".."9"}, (c) => not List.Contains({"0".."9"}, c)`, `[${DG}]`, `[^${DG}]`], nd: [`(c) => not List.Contains({"0".."9"}, c), {"0".."9"}`, `[^${DG}]`, `[${DG}]`] }[kind];
    const re = new RegExp(`(?<=${defs[1]})(?=${defs[2]})`);
    return splitSteps(col, `Splitter.SplitTextByCharacterTransition(${defs[0]})`, pieces(i, (s) => s.split(re)), { by: tr("transición de caracteres") });
  },
  countRows() { if (needTable()) return addStep("Filas contadas", (P) => `Table.RowCount(${P})`); },
  toList() { const c = needCols(); if (c) return addStep("Convertido en lista", (P) => `Table.Column(${P}, ${mStr(c[0])})`); },
  removeErrors() { if (needTable()) { const c = PQ.selCols.length ? PQ.selCols : colNames(); return addStep("Errores quitados", (P) => `Table.RemoveRowsWithErrors(${P}, ${mCols(c)})`); } },
  keepDups() { if (needTable()) { const c = PQ.selCols.length ? PQ.selCols : colNames(); return addStep("Duplicados mantenidos", (P) => `Table.RemoveColumns(Table.NestedJoin(${P}, ${mCols(c)}, Table.SelectRows(Table.Group(${P}, ${mCols(c)}, {{"__n", each Table.RowCount(_), Int64.Type}}), each [__n] > 1), ${mCols(c)}, "__d", JoinKind.Inner), {"__d"})`); } },
  keepErrors() { if (needTable()) { const c = PQ.selCols.length ? PQ.selCols : colNames(); return addStep("Errores mantenidos", (P) => `Table.SelectRowsWithErrors(${P}, ${mCols(c)})`); } },
  async alternate() {
    if (!needTable()) return;
    const v = await form("Quitar filas alternas", [numField("a", tr("Primera fila que se debe quitar"), 1), numField("r", tr("Número de filas que se quitarán"), 1), numField("k", tr("Número de filas que se mantendrán"), 1)], { check: (x) => (x.a >= 1 && x.r >= 1 && x.k >= 1 ? "" : tr("Los valores deben ser números enteros mayores que 0")) });
    if (v) return addStep("Filas alternas quitadas", (P) => `Table.AlternateRows(${P}, ${v.a - 1}, ${v.r}, ${v.k})`);
  },
  async typeLocale() {
    const c = needCols(); if (!c) return;
    const v = await form("Cambiar tipo con configuración regional", [{ id: "t", label: tr("Tipo de datos"), type: "select", options: TYM.filter((t) => t !== "-").map((t) => [t[1], t[0]]), value: "type date" },
      { id: "l", label: tr("Configuración regional"), type: "select", options: [["es-ES", "Español (España)"], ["es-MX", "Español (México)"], ["en-US", "Inglés (Estados Unidos)"], ["en-GB", "Inglés (Reino Unido)"], ["fr-FR", "Francés (Francia)"], ["de-DE", "Alemán (Alemania)"], ["pt-BR", "Portugués (Brasil)"]], value: "es-ES" }]);
    if (v) return addStep("Tipo cambiado con configuración regional", (P) => `Table.TransformColumnTypes(${P}, ${mList(c.map((x) => `{${mStr(x)}, ${v.t}}`))}, ${mStr(v.l)})`);
  },
  async gotoCol() {
    if (!needTable()) return;
    const q = inp("", { placeholder: tr("Buscar columnas"), "aria-label": tr("Buscar columnas") }), list = h("div", { class: "pq-clist" });
    let pick = colNames()[0];
    const draw = () => list.replaceChildren(...colNames().filter((c) => c.toLowerCase().includes(q.value.toLowerCase())).map((c) => h("label", { class: "pq-chk" }, h("input", { type: "radio", name: "pqgo", checked: c === pick, onchange: () => (pick = c) }), c)));
    q.addEventListener("input", draw); draw();
    const r = await pqDlg("Ir a columna", h("div", { class: "pq-form" }, q, list), { onok: () => pick });
    if (r && r !== true) { selectCol(r, {}); const th = [...document.querySelectorAll("#pq-grid th[data-i]")][colNames().indexOf(r)]; th && th.scrollIntoView({ inline: "center", block: "nearest" }); }
  },
  async expand() {
    const c = needCols(); if (!c) return;
    const col = c[0], k = colKind(colNames().indexOf(col));
    if (k === "list") { popAt($('#pq-rib [data-l="Expandir"]'), [{ l: tr("Expandir a nuevas filas"), fn: () => addStep(tr("Expandido {0}", col), (P) => `Table.ExpandListColumn(${P}, ${mStr(col)})`) }, { l: tr("Extraer valores..."), fn: () => EXTRA.extractList(col) }]); return; }
    if (k !== "table" && k !== "record") { toast(tr("La columna seleccionada no contiene datos estructurados"), true); return; }
    let fields;
    try { const e = `Table.Column(${selStepId()}, ${mStr(col)})`; const r = await evalOnStep(k === "table" ? `Table.Combine(List.RemoveNulls(${e}))` : `Table.FromRecords(List.RemoveNulls(${e}))`, 0); fields = r.columns; } catch (e) { toast(e.message || String(e), true); return; }
    const list = checkList(fields, fields), pre = chk(tr("Usar el nombre de columna original como prefijo"), true);
    const r = await pqDlg("Expandir", h("div", { class: "pq-form" }, list.el, pre), { onok: () => { const g = list.get(); if (!g.length) throw new Error(tr("Elige al menos una columna")); return { g, p: pre.box.checked }; } });
    if (!r || r === true) return;
    const names = r.g.map((f) => (r.p ? `${col}.${f}` : f));
    return addStep(tr("Se expandió {0}", col), (P) => `Table.Expand${k === "table" ? "Table" : "Record"}Column(${P}, ${mStr(col)}, ${mCols(r.g)}, ${mCols(names)})`);
  },
  async extractList(col) {
    const v = await form("Extraer valores de la lista", [{ id: "d", label: tr("Separador"), type: "select", options: DELIMS, value: "," }, { id: "x", label: tr("Separador personalizado") }], { check: (x) => (x.d === "custom" && !x.x ? tr("Escribe el separador") : "") });
    if (v) return addStep("Valores extraídos", (P) => `Table.TransformColumns(${P}, {{${mStr(col)}, each Text.Combine(List.Transform(_, Text.From), ${mStr(dval(v))}), type text}})`);
  },
  async aggregate() {
    const c = needCols(); if (!c) return;
    const col = c[0];
    if (colKind(colNames().indexOf(col)) !== "table") { toast(tr("Selecciona una columna de tablas"), true); return; }
    let fields;
    try { fields = (await evalOnStep(`Table.Combine(List.RemoveNulls(Table.Column(${selStepId()}, ${mStr(col)})))`, 0)).columns; } catch (e) { toast(e.message || String(e), true); return; }
    const f = sel(fields.map((x) => [x, x]), fields[0]), g = sel([["List.Sum", "Suma"], ["List.Min", "Mínimo"], ["List.Max", "Máximo"], ["List.Average", "Promedio"], ["List.Count", "Recuento"]], "List.Sum");
    const r = await pqDlg("Agregar", h("div", { class: "pq-form" }, frow(tr("Columna"), f), frow(tr("Función de agregación"), g)), { onok: () => ({ f: f.value, g: g.value }) });
    if (r && r !== true) return addStep("Tabla agregada", (P) => `Table.AggregateTableColumn(${P}, ${mStr(col)}, {{${mStr(r.f)}, ${r.g}, ${mStr(`${g.selectedOptions[0].textContent} de ${r.f}`)}}})`);
  },
  async script(lang) {
    if (!needTable()) return;
    const ta = h("textarea", { rows: 10, spellcheck: false, "aria-label": tr("Script de ") + lang, class: "pq-adv", style: "height:220px" }, `# 'dataset' contiene los datos de entrada como un marco de datos\n# El script debe dejar el resultado en un marco de datos`);
    await pqDlg(`Ejecutar script de ${lang}`, h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, tr("Escribe un script que use «dataset» como entrada.")), ta,
      h("p", { class: "pq-syn bad" }, tr("Binam Data no incluye un entorno de {0}: el script no se puede ejecutar y no se agregó ningún paso.", lang))), { wide: true, ok: null, cancel: "Cerrar" });
  },
  async invoke() {
    if (!needTable()) return;
    const fns = PQ.list.filter((q) => /^\s*\(/.test(q.m) && /=>/.test(q.m));
    if (!fns.length) { toast(tr("No hay consultas de función. Crea una escribiendo «(x) => …» en el Editor avanzado."), true); return; }
    const f = sel(fns.map((q) => [q.name, q.name]), fns[0].name), nm = inp(uniqName(tr("Invocar función personalizada"), colNames())), argRows = h("div", { class: "pq-grows" });
    const draw = () => {
      const q = fns.find((x) => x.name === f.value), ps = ((q.m.match(/^\s*\(([^)]*)\)/) || [])[1] || "").split(",").map((s) => s.trim().replace(/^optional\s+/, "").split(/\s+as\s+/)[0]).filter(Boolean);
      argRows.replaceChildren(...ps.map((p) => { const c = sel(colNames().map((x) => [x, x]), colNames()[0]); const r = h("div", { class: "pq-grow" }, h("span", {}, p), c); r.get = () => c.value; return r; }));
    };
    f.addEventListener("change", draw); draw();
    const r = await pqDlg("Invocar función personalizada", h("div", { class: "pq-form" }, frow(tr("Nombre de columna nueva"), nm), frow(tr("Consulta de función"), f), h("div", { class: "fl strong" }, "Argumentos"), argRows),
      { onok: () => { if (!nm.value.trim()) throw new Error(tr("Escribe un nombre de columna")); if (colNames().includes(nm.value.trim())) throw new Error(tr("Ya existe una columna con ese nombre")); return { n: nm.value.trim(), f: f.value, a: [...argRows.children].map((x) => x.get()) }; } });
    if (r && r !== true) return addStep("Función personalizada invocada", (P) => `Table.AddColumn(${P}, ${mStr(r.n)}, each ${mId(r.f)}(${r.a.map(mFld).join(", ")}))`);
  },
};
Object.assign(A, EXTRA);

/* ---- Column from examples: infer a text expression from a few typed outputs ---- */
const exStr = (v) => (v == null ? "" : typeof v === "boolean" ? (v ? "true" : "false") : String(v));
function exGenerators(i, kind) {
  const nm = colNames()[i], X = mFld(nm), g = [], txt = (m, f) => g.push({ m, f: (v) => (v == null ? null : f(exStr(v))) });
  txt(`Text.Upper(${X})`, (s) => s.toUpperCase()); txt(`Text.Lower(${X})`, (s) => s.toLowerCase());
  txt(`Text.Proper(${X})`, (s) => s.toLowerCase().replace(/(^|[^\p{L}\p{N}])(\p{L})/gu, (_, a, b) => a + b.toUpperCase())); txt(`Text.Trim(${X})`, (s) => s.trim());
  txt(`Text.From(Text.Length(${X}))`, (s) => String(s.length));
  if (kind !== "text") txt(`Text.From(${X})`, (s) => s);
  if (/date/.test(kind)) {
    const d = (re, m, f) => g.push({ m, f: (v) => { const x = String(v).match(/^(\d{4})-(\d\d)-(\d\d)/); return x ? String(f(+x[1], +x[2], +x[3])) : null; } });
    d(0, `Text.From(Date.Year(${X}))`, (y) => y); d(0, `Text.From(Date.Month(${X}))`, (y, m) => m); d(0, `Text.From(Date.Day(${X}))`, (y, m, dd) => dd);
    d(0, `Text.From(Date.QuarterOfYear(${X}))`, (y, m) => Math.ceil(m / 3)); d(0, `Text.From(Date.DayOfWeek(${X}))`, (y, m, dd) => new Date(Date.UTC(y, m - 1, dd)).getUTCDay());
  }
  return g;
}
/* candidates derived from the first example that needs them (fixed start/length, delimiters) */
function exDerived(i, ex) {
  const X = mFld(colNames()[i]), out = [];
  for (const [ri, o] of ex) {
    const v = PQ.run.rows[ri][i];
    if (typeof v !== "string" || !o) continue;
    const at = v.indexOf(o);
    if (at < 0) continue;
    if (at === 0) out.push({ m: `Text.Start(${X}, ${o.length})`, f: (x) => exStr(x).slice(0, o.length) });
    if (at + o.length === v.length) out.push({ m: `Text.End(${X}, ${o.length})`, f: (x) => exStr(x).slice(-o.length) });
    out.push({ m: `Text.Middle(${X}, ${at}, ${o.length})`, f: (x) => exStr(x).substr(at, o.length) });
    for (const d of new Set(v.replace(/[\p{L}\p{N}]/gu, "").split(""))) {
      if (v.slice(0, v.indexOf(d)) === o) out.push({ m: `Text.BeforeDelimiter(${X}, ${mStr(d)})`, f: (x) => { const s = exStr(x), k = s.indexOf(d); return k < 0 ? "" : s.slice(0, k); } });
      if (v.slice(v.indexOf(d) + d.length) === o) out.push({ m: `Text.AfterDelimiter(${X}, ${mStr(d)})`, f: (x) => { const s = exStr(x), k = s.indexOf(d); return k < 0 ? "" : s.slice(k + d.length); } });
    }
    break;
  }
  return out;
}
/* "A - B": literal text mixed with whole column values */
function exTemplate(cols, ex) {
  let tpl = null;
  for (const [ri, o] of ex) {
    const row = PQ.run.rows[ri], t = [];
    let p = 0, lit = "";
    while (p < o.length) {
      let best = null;
      for (const ci of cols) { const s = exStr(row[ci]); if (s && o.startsWith(s, p) && (!best || s.length > best.s.length)) best = { ci, s }; }
      if (best) { if (lit) t.push({ lit }); lit = ""; t.push({ ci: best.ci }); p += best.s.length; } else { lit += o[p++]; }
    }
    if (lit) t.push({ lit });
    if (!t.some((x) => x.ci != null)) return null;
    if (tpl && JSON.stringify(tpl) !== JSON.stringify(t)) return null;
    tpl = t;
  }
  if (!tpl) return null;
  return { m: tpl.map((x) => (x.lit != null ? mStr(x.lit) : `Text.From(${mFld(colNames()[x.ci])})`)).join(" & "), f: (row) => tpl.map((x) => (x.lit != null ? x.lit : exStr(row[x.ci]))).join("") };
}
function exInfer(cols, ex) {
  if (!ex.size) return null;
  const rows = PQ.run.rows, okAll = (c, byRow) => [...ex].every(([ri, o]) => c.f(byRow ? rows[ri] : rows[ri][c.ci]) === o);
  for (const i of cols) {
    const cands = [...exGenerators(i, colKind(i)), ...exDerived(i, ex)];
    for (const c of cands) { c.ci = i; if (okAll(c, false)) return { m: c.m, f: (row) => c.f(row[i]) }; }
  }
  const t = exTemplate(cols, ex);
  return t && [...ex].every(([ri, o]) => t.f(rows[ri]) === o) ? t : null;
}
A.fromExamples = async function () {
  if (!needTable()) return;
  const cols = PQ.selCols.length ? PQ.selCols.map((c) => colNames().indexOf(c)) : colNames().map((_, i) => i), rows = PQ.run.rows.slice(0, 12);
  const ex = new Map(), name = inp(uniqName(tr("Columna") + "1", colNames())), fx = h("div", { class: "pq-syn" }), cells = [];
  const redraw = () => {
    const f = exInfer(cols, ex);
    fx.className = "pq-syn" + (ex.size ? (f ? " ok" : " bad") : ""); fx.textContent = !ex.size ? tr("Escribe ejemplos en la columna nueva (al menos uno).") : f ? "Fórmula de columna: = " + f.m : tr("No se pudo deducir una transformación con estos ejemplos. Prueba con más ejemplos.");
    rows.forEach((r, ri) => { if (!ex.has(ri)) { const v = f ? f.f(r) : null; cells[ri].value = v == null ? "" : v; cells[ri].classList.add("auto"); } });
    return f;
  };
  const tbl = h("table", {}, h("thead", {}, h("tr", {}, cols.map((i) => h("th", {}, colNames()[i])), h("th", { class: "newc" }, tr("Columna nueva")))),
    h("tbody", {}, rows.map((r, ri) => { const c = inp("", { "aria-label": tr("Ejemplo fila ") + (ri + 1), oninput: (e) => { e.target.classList.remove("auto"); if (e.target.value === "") ex.delete(ri); else ex.set(ri, e.target.value); redraw(); } }); cells[ri] = c; return h("tr", {}, cols.map((i) => h("td", {}, exStr(r[i]))), h("td", { class: "newc" }, c)); })));
  const r = await pqDlg("Agregar columna a partir de ejemplos", h("div", { class: "pq-form" }, frow(tr("Nombre de columna nueva"), name), h("div", { class: "pq-enter pq-exg" }, tbl), fx), { wide: true, onok: () => {
    const f = redraw(); if (!f) throw new Error(tr("Escribe ejemplos que permitan deducir una transformación")); if (!name.value.trim() || colNames().includes(name.value.trim())) throw new Error(tr("Escribe un nombre de columna nuevo y único")); return { n: name.value.trim(), m: f.m }; } });
  if (r && r !== true) return addStep("Personalizada agregada", (P) => `Table.AddColumn(${P}, ${mStr(r.n)}, each ${r.m}, type text)`);
};

/* ================= data sources, parameters, advanced editor ================= */
function guessDelim(text) { const l = text.split(/\r?\n/)[0] || ""; return [",", ";", "\t", "|"].map((d) => [d, l.split(d).length]).sort((a, b) => b[1] - a[1])[0][0]; }
const baseName = (f) => f.replace(/\.[^.]+$/, "").replace(/[_]+/g, " ").trim() || "Datos";
async function afterLoadDetect() { PQ.selCols = []; if (PQ.run && PQ.run.columns.length) await A.detect(); }
function pickFile(accept, onText) {
  return new Promise((res) => {
    const f = h("input", { type: "file", accept, style: "display:none", onchange: async (e) => {
      const file = e.target.files[0]; f.remove();
      if (!file) return res();
      if (file.size > 4e6) { toast(tr("Archivo demasiado grande para incrustarlo (máx. 4 MB)"), true); return res(); }
      try { await onText(await FMT.readText(file), file.name); } finally { res(); }
    } });
    document.body.append(f); f.click();
  });
}
async function importCsv(text, fname) {
  rememberSrc("Texto o CSV: " + fname, () => importCsv(text, fname));
  const d = guessDelim(text);
  await newQuery(baseName(fname), `let\n    Origen = Csv.Document(Text.ToBinary(${mStr(text)}), [Delimiter=${mStr(d)}, QuoteStyle=QuoteStyle.Csv]),\n    #"Encabezados promovidos" = Table.PromoteHeaders(Origen, [PromoteAllScalars=true])\nin\n    #"Encabezados promovidos"`);
  await afterLoadDetect();
}
async function enterData() {
  /* Desktop (pq2/d.png): cuadrícula con 1 columna y 1 fila, «+» en la cabecera añade columnas y «+» en el margen añade filas, campo Nombre y Esc pide confirmación */
  const cols = ["Columna1"], data = [[""]];
  const name = inp(tr("Tabla"), { "aria-label": tr("Nombre") }), box = h("div", { class: "pq-enter" });
  const draw = () => {
    box.replaceChildren(h("table", {}, h("thead", {}, h("tr", {}, h("th", { class: "rn" }), cols.map((c, i) => h("th", {}, inp(c, { "aria-label": tr("Nombre de columna ") + (i + 1), oninput: (e) => (cols[i] = e.target.value) }))),
      h("th", { class: "add", title: tr("Agregar columna"), role: "button", "aria-label": tr("Agregar columna"), onclick: () => { cols.push(uniqName(tr("Columna") + (cols.length + 1), cols)); data.forEach((r) => r.push("")); draw(); } }, ico("plus", 12)))),
      h("tbody", {}, data.map((r, k) => h("tr", {}, h("th", { class: "rn" }, String(k + 1)), r.map((v, i) => h("td", {}, inp(v, { oninput: (e) => (r[i] = e.target.value) }))), h("td", {}))),
        h("tr", {}, h("th", { class: "rn add", title: tr("Agregar fila"), role: "button", "aria-label": tr("Agregar fila"), onclick: () => { data.push(cols.map(() => "")); draw(); } }, ico("plus", 12)), cols.map(() => h("td", {})), h("td", {})))));
  };
  draw();
  const body = h("div", { class: "pq-form" }, box, h("label", { class: "pq-frow", style: "flex-direction:row;align-items:center;gap:8px" }, h("span", { class: "fl" }, tr("Nombre:")), name));
  const r = await pqDlg("Crear tabla", body, { wide: true, ok: tr("Aceptar"), guard: () => pqDlg("Crear tabla", h("p", { class: "pq-msg" }, tr("¿Está seguro de que quiere salir?")), { ok: "Sí", cancel: "No" }).then((x) => x !== null), onok: () => {
    if (!name.value.trim()) throw new Error("Escribe un nombre");
    const cn = cols.map((c) => c.trim());
    if (cn.some((c) => !c) || new Set(cn).size !== cn.length) throw new Error(tr("Los nombres de columna deben ser únicos y no estar vacíos"));
    return { n: name.value.trim(), rows: data.filter((r) => r.some((v) => v !== "")) };
  } });
  if (!r) return;
  const cell = (v) => (v === "" ? "null" : mStr(v));
  await newQuery(r.n, `let
    Origen = #table(${mCols(cols.map((c) => c.trim()))}, ${mList(r.rows.map((row) => mList(row.map(cell))))})
in
    Origen`);
  await afterLoadDetect();
}
const blankQuery = () => newQuery(tr("Consulta"), 'let\n    Origen = ""\nin\n    Origen');
async function newParam() { await manageParams(true); }

/* Local-machine connectors: the browser cannot give a file path, so the user types it; the server (loopback only) reads it. */
async function askPath(title, label, hint, extra, formats = []) {
  const p = inp("", { "aria-label": label, placeholder: hint }), more = extra ? extra() : null;
  const icons = formats.length ? h("div", { class: "file-icon-list" }, formats.map((format) => fileIcon(format, 32))) : null;
  return pqDlg(title, h("div", { class: "pq-form" }, icons, frow(label, p), more && more.el), { ok: tr("Aceptar"), onok: () => { if (!p.value.trim()) throw new Error(tr("Escribe una ruta")); return { path: p.value.trim(), more: more && more.get() }; } });
}
const pathBase = (p) => (p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || "Datos").replace(/\.[^.]+$/, "");
/* lists the Item/Kind rows of a navigation table and loads the chosen one */
async function navigate(title, src, hint) {
  let r;
  try { r = await api("POST", "/api/m/run", { m: `Table.RemoveColumns(${src}, {"Data","Table"}, MissingField.Ignore)`, limit: 500 }); } catch (e) { toast(e.message || String(e), true); return; }
  const items = FMT.navItems(r.columns, r.rows, hint);
  if (!items.length) {
    // not a navigation table (an XML with a single table): load it as it is
    if (hint === "xml") { await newQuery(String(title).replace(/^Navegador: /, ""), `let
    Origen = ${src}
in
    Origen`); await afterLoadDetect(); return; }
    toast(tr("No hay nada que cargar en este origen"), true); return;
  }
  let pick = items[0];
  const list = h("div", { class: "pq-nav" }, items.map((it) => h("label", { class: "pq-chk" }, h("input", { type: "radio", name: "pqnav", checked: it === pick, onchange: () => (pick = it) }), `${it.label}  (${it.kind})`)));
  const ok = await pqDlg(title, h("div", { class: "pq-form" }, h("p", { class: "muted" }, tr("Elige la tabla u hoja que quieres cargar")), list), { ok: "Cargar" });
  if (!ok) return;
  await newQuery(String(pick.label), FMT.loadM(src, { ...pick, promote: pick.promote && /^Excel/.test(src) }));
  await afterLoadDetect();
}
/* Excel: the browser gives the file bytes, not a path; they travel inside the query as Base64 (Binary.FromText) */
function pickBin(accept, onBin) {
  const f = h("input", { type: "file", accept, style: "display:none", onchange: async (e) => {
    const file = e.target.files[0]; f.remove();
    if (!file) return;
    if (file.size > 6e6) { toast(tr("Archivo demasiado grande para incrustarlo (máx. 6 MB)"), true); return; }
    const u = new Uint8Array(await file.arrayBuffer()); let s = "";
    for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000));
    await onBin(btoa(s), file.name);
  } });
  document.body.append(f); f.click();
}
const excelWorkbookM = (binary, delayTypes = true) => `Excel.Workbook(${binary}, [DelayTypes=${delayTypes}, ReadNumericDates=true])`;
const excelSrc = (b64) => excelWorkbookM(`Binary.FromText(${mStr(b64)}, BinaryEncoding.Base64)`);
function importExcel() { return FMT.pickAny("Libro de Excel", (f) => FMT.importSource("Libro de Excel", { file: f })); }
async function openExcel(b64, fname) {
  rememberSrc(tr("Libro de Excel: ") + fname, () => openExcel(b64, fname));
  await navigate("Navegador: " + fname, excelSrc(b64));
}
async function importSqlite(pre) {
  const r = pre || await askPath("SQLite", tr("Ruta de la base de datos"), "C:\\datos\\base.db");
  if (r) { rememberSrc("SQLite: " + r.path, importSqlite); await navigate("Navegador: SQLite", `Sqlite.Database(${mStr(r.path)})`, "db"); }
}
/* ODBC: the connection string is stored WITHOUT user and password; those only live in the server's memory (POST /api/odbc/credentials) */
async function importOdbc(pre) {
  let r = pre;
  if (!r) {
    const cs = inp("", { "aria-label": tr("Cadena de conexión"), placeholder: tr("DSN=mi_origen   o   Driver={…};DBQ=C:\\datos\\base.accdb") }), u = inp("", { "aria-label": tr("Usuario (opcional)") });
    const p = h("input", { type: "password", autocomplete: "off", "aria-label": tr("Contraseña (opcional)") }), sql = h("textarea", { rows: 3, spellcheck: false, "aria-label": tr("Instrucción SQL (opcional)") });
    r = await pqDlg("ODBC", h("div", { class: "pq-form" }, frow(tr("Cadena de conexión (sin credenciales)"), cs), frow(tr("Usuario"), u), frow(tr("Contraseña"), p, tr("Solo se guarda en memoria durante esta sesión, nunca en el proyecto")), frow("Instrucción SQL (opcional)", sql, tr("Solo lectura: una instrucción SELECT"))),
      { ok: tr("Aceptar"), onok: () => { if (!cs.value.trim()) throw new Error("Escribe la cadena de conexión o DSN=nombre"); return { cs: cs.value.trim(), uid: u.value, pwd: p.value, sql: sql.value.trim() }; } });
  }
  if (!r) return;
  let info;
  try { info = await api("POST", "/api/odbc/credentials", { cs: r.cs, uid: r.uid || "", pwd: r.pwd || "" }); } catch (e) { toast(e.message || String(e), true); return; }
  if (info.removed.length) toast(tr("Se quitó de la cadena: ") + info.removed.join(", ") + ". El usuario y la contraseña no se guardan en el proyecto.");
  rememberSrc("ODBC: " + info.cs, () => importOdbc({ cs: info.cs, sql: r.sql }));
  if (r.sql) { await newQuery(tr("Consulta"), `let\n    Origen = Odbc.Query(${mStr(info.cs)}, ${mStr(r.sql)})\nin\n    Origen`); await afterLoadDetect(); }
  else await navigate("Navegador: ODBC", `Odbc.DataSource(${mStr(info.cs)})`, "db");
}
async function importFolder(pre) {
  const c = chk(tr("Combinar los archivos CSV de la carpeta"), true);
  const r = pre || await askPath("Carpeta", tr("Ruta de la carpeta"), "C:\\datos\\ventas", () => ({ el: c, get: () => c.box.checked }));
  if (!r) return;
  rememberSrc("Carpeta: " + r.path, importFolder);
  const csv = `    Csv = Table.SelectRows(Origen, each Text.Lower([Extension]) = ".csv"),\n    Tablas = Table.AddColumn(Csv, "Datos", each Table.PromoteHeaders(Csv.Document([Content], [Delimiter=",", QuoteStyle=QuoteStyle.Csv]), [PromoteAllScalars=true])),\n    Combinado = Table.Combine(Tablas[Datos])\nin\n    Combinado`;
  const plain = `    Quitadas = Table.RemoveColumns(Origen, {"Attributes"})\nin\n    Quitadas`;
  await newQuery(pathBase(r.path), `let\n    Origen = Folder.Files(${mStr(r.path)}),\n${r.more ? csv : plain}`);
  await afterLoadDetect();
}
function urlParamOptions() {
  loadFromModel(false);
  return [["", tr("Sin parámetro")], ...PQ.list.filter((q) => {
    const info = paramInfo(q.m);
    return isParam(q.m) && info?.type === "Text";
  }).map((q) => [q.name, q.name])];
}
const sourceUrl = (path, param) => param ? mId(param) + (path ? " & " + mStr(path) : "") : mStr(path);
const odataQuery = (path, param) => 'let\n    Origen = OData.Feed(' + sourceUrl(path, param) + ')\nin\n    Origen';
const addressFields = () => [
  { id: "path", label: tr("Dirección URL"), hint: tr("Si eliges un parámetro, este texto se añade al final de su valor.") },
  { id: "param", label: tr("Parámetro de URL"), type: "select", value: "", options: urlParamOptions() },
];
const checkAddress = (v) => v.path.trim() || v.param ? "" : tr("Escribe una dirección URL o elige un parámetro.");
async function importOData() {
  const r = await form("OData", addressFields(), { check: checkAddress });
  if (!r) return;
  const load = async () => { await newQuery("OData", odataQuery(r.path.trim(), r.param)); await afterLoadDetect(); };
  rememberSrc("OData: " + (r.param || r.path), load);
  await load();
}
async function importWeb(pre) {
  const r = pre || await form("Web", [
    ...addressFields(),
    { id: "more", label: tr("Formato"), type: "select", options: [["json", "JSON"], ["csv", "CSV"], ["text", "Texto"]], value: "json" },
  ], { check: checkAddress });
  if (!r) return;
  rememberSrc("Web: " + (r.param || r.path), () => importWeb(r));
  const w = "Web.Contents(" + sourceUrl(r.path.trim(), r.param) + ")";
  const body = r.more === "csv" ? `    Origen = Csv.Document(${w}, [Delimiter=",", QuoteStyle=QuoteStyle.Csv]),\n    Encabezados = Table.PromoteHeaders(Origen, [PromoteAllScalars=true])\nin\n    Encabezados`
    : r.more === "text" ? `    Origen = Text.FromBinary(${w})\nin\n    Origen`
    : `    Origen = Json.Document(${w}),\n    Tabla = try Table.FromRecords(Origen) otherwise Record.ToTable(Origen)\nin\n    Tabla`;
  await newQuery("Web", `let\n${body}`);
  await afterLoadDetect();
}

const CONNECTORS = [
  { n: "Texto o CSV", c: "Archivo", i: "qtable", fn: () => FMT.pickAny("Texto o CSV", (f) => FMT.importSource("Texto o CSV", { file: f })) }, { n: "JSON", c: "Archivo", i: "qfunc", fn: () => FMT.pickAny("JSON", (f) => FMT.importSource("JSON", { file: f })) },
  { n: "Libro de Excel", c: "Archivo", i: "excel", fn: () => FMT.pickAny("Libro de Excel", (f) => FMT.importSource("Libro de Excel", { file: f })) }, { n: "XML", c: "Archivo", i: "qext", fn: () => FMT.pickAny("XML", (f) => FMT.importSource("XML", { file: f })) }, { n: "PDF", c: "Archivo", i: "qfiles", fn: () => FMT.pickAny("PDF", (f) => FMT.importSource("PDF", { file: f })) }, { n: "Parquet", c: "Archivo", i: "qtable", fn: () => FMT.pickAny("Parquet", (f) => FMT.importSource("Parquet", { file: f })) }, { n: "Carpeta", c: "Archivo", i: "qfolder", fn: importFolder },
  { n: "Base de datos de SQL Server", c: "Base de datos", i: "db", fn: () => ACT.getdata("Base de datos de SQL Server") }, { n: "Base de datos PostgreSQL", c: "Base de datos", i: "db", fn: () => ACT.getdata("Base de datos PostgreSQL") }, { n: "Base de datos MySQL", c: "Base de datos", i: "db", fn: () => ACT.getdata("Base de datos MySQL") }, { n: "ODBC", c: "Base de datos", i: "db", fn: importOdbc }, { n: "SQLite", c: "Base de datos", i: "db", fn: importSqlite },
  { n: "Web", c: "Otros", i: "search", fn: importWeb }, { n: "OData", c: "Otros", i: "db", fn: importOData }, { n: "Entrada de datos", c: "Otros", i: "enter", fn: enterData }, { n: "Consulta en blanco", c: "Otros", i: "newpage", fn: blankQuery }, { n: "Parámetro", c: "Otros", i: "qparam", fn: newParam },
];
async function sourceDlg() {
  let cat = "Todo", pick = null;
  const cats = ["Todo", "Archivo", "Base de datos", "Otros"], list = h("div", { class: "pq-tiles" }), catEl = h("div", { class: "pq-cats", role: "tablist" }), q = h("input", { placeholder: tr("Buscar"), "aria-label": tr("Buscar orígenes de datos") });
  const draw = () => {
    catEl.replaceChildren(...cats.map((c) => h("button", { class: "ghost" + (c === cat ? " on" : ""), onclick: () => { cat = c; draw(); } }, tr(c))));
    const s = q.value.trim().toLowerCase();
    list.replaceChildren(...CONNECTORS.filter((c) => (cat === "Todo" || c.c === cat) && (!s || (tr(c.n).toLowerCase().includes(s) || c.n.toLowerCase().includes(s)))).map((c) => h("button", { class: "pq-tile" + (c === pick ? " on" : "") + (c.dis ? " dis" : ""), title: c.dis ? tr("Aún no disponible en Binam Data") : tr(c.n), "aria-disabled": c.dis ? "true" : null,
      onclick: () => { if (c.dis) return; pick = c; draw(); }, ondblclick: () => { if (!c.dis) { pick = c; document.querySelector(".pq-dlg [data-ok]").click(); } } }, ico(c.i, 28), h("span", {}, tr(c.n)), c.dis ? h("small", {}, tr("No disponible")) : null)));
  };
  q.addEventListener("input", draw); draw();
  const r = await pqDlg(tr("Obtener datos"), h("div", { class: "pq-src" }, h("div", { class: "pq-srcl" }, q, catEl), list), { wide: true, ok: tr("Conectar"), cls: "no-enter-all", onok: () => { if (!pick) throw new Error(tr("Elige un origen de datos")); return pick; } });
  if (r) await r.fn();
}

async function manageParams(addNew) {
  const items = PQ.list.filter((q) => isParam(q.m)).map((q) => { const p = paramInfo(q.m) || { value: "", type: "Any", required: true, desc: "", list: null }; return { orig: q.name, name: q.name, ...p, sug: p.list ? "list" : "any" }; });
  const cur = PQ.list.find((q) => q.name === PQ.cur);
  let k = items.findIndex((p) => cur && p.orig === cur.name);
  const mk = () => ({ orig: null, name: uniqName(tr("Parámetro"), items.map((x) => x.name).concat(PQ.list.map((x) => x.name))), type: "Text", value: "", required: true, desc: "", list: null, sug: "any" });
  if (addNew || !items.length) { items.push(mk()); k = items.length - 1; }
  if (k < 0) k = 0;
  const left = h("div", { class: "pq-plist", role: "listbox", "aria-label": tr("Parámetros") }), right = h("div", { class: "pq-form pq-pr" });
  const draw = () => {
    left.replaceChildren(h("div", { class: "pq-pnew" }, h("button", { class: "ghost link", "data-l": "Nuevo", onclick: () => { items.push(mk()); k = items.length - 1; draw(); } }, tr("Nuevo"))),
      ...items.map((p, i) => h("div", { class: "pq-pitem" + (i === k ? " on" : ""), role: "option", onclick: () => { k = i; draw(); } }, h("span", { class: "p123" }, "123"), h("span", { class: "nm" }, p.name),
        i === k ? h("button", { class: "ghost x", title: tr("Eliminar parámetro"), "aria-label": tr("Eliminar parámetro ") + p.name, onclick: (e) => { e.stopPropagation(); items.splice(k, 1); k = Math.max(0, k - 1); draw(); } }, ico("qx", 11)) : null)));
    const p = items[k];
    if (!p) { right.replaceChildren(h("p", { class: "muted" }, tr("No hay parámetros. Usa «Nuevo» para crear uno."))); return; }
    const n = inp(p.name, { "aria-label": tr("Nombre"), oninput: (e) => { p.name = e.target.value; left.querySelectorAll(".pq-pitem .nm")[k].textContent = p.name; } });
    const d = h("textarea", { rows: 3, "aria-label": tr("Descripción"), spellcheck: false, oninput: (e) => (p.desc = e.target.value) }, p.desc || "");
    const t = sel(PTYPES, p.type); t.onchange = () => { p.type = t.value; draw(); };
    const sg = sel([["any", "Cualquier valor"], ["list", "Lista de valores"]], p.sug); sg.onchange = () => { p.sug = sg.value; if (p.sug === "list" && !p.list) p.list = p.value === "" ? [] : [p.value]; draw(); };
    const req = chk(tr("Requerido"), p.required); req.box.onchange = () => (p.required = req.box.checked);
    const rows = [frow(tr("Nombre"), n), frow(tr("Descripción"), d), req, frow(tr("Tipo"), t), frow(tr("Valores sugeridos"), sg)];
    if (p.sug === "list") {
      const ta = h("textarea", { rows: 4, "aria-label": tr("Lista de valores"), spellcheck: false, placeholder: tr("Un valor por línea"), oninput: (e) => { p.list = e.target.value.split("\n").map((x) => x.trim()).filter(Boolean); } }, (p.list || []).join("\n"));
      ta.addEventListener("change", draw);
      rows.push(frow(tr("Lista de valores"), ta));
      const vs = sel((p.list || []).map((x) => [x, x]).concat(p.list && p.list.includes(p.value) ? [] : [[p.value, p.value]]), p.value); vs.onchange = () => (p.value = vs.value);
      rows.push(frow(tr("Valor actual"), vs));
    } else rows.push(frow(tr("Valor actual"), inp(p.value, { "aria-label": tr("Valor actual"), oninput: (e) => (p.value = e.target.value) }), p.type === "Date" ? "AAAA-MM-DD" : p.type === "DateTime" ? "AAAA-MM-DD HH:MM:SS" : null));
    right.replaceChildren(...rows);
  };
  draw();
  const r = await pqDlg(tr("Administrar parámetros"), h("div", { class: "pq-pm" }, left, right), { wide: true, cls: "pq-big", ok: tr("Aceptar"), onok: () => {
    const names = items.map((p) => p.name.trim());
    if (names.some((x) => !x)) throw new Error(tr("Todos los parámetros necesitan nombre"));
    if (new Set(names.map((x) => x.toLowerCase())).size !== names.length) throw new Error(tr("Los nombres de parámetro deben ser únicos"));
    const clash = items.find((p) => PQ.list.some((q) => q.name.toLowerCase() === p.name.trim().toLowerCase() && q.name !== p.orig));
    if (clash) throw new Error(`Ya existe una consulta llamada «${clash.name}»`);
    return items.map((p) => ({ ...p, name: p.name.trim(), m: paramM(p.value, p.type, p.required, { desc: p.desc, list: p.sug === "list" ? p.list : null }) }));
  } });
  if (!r || r === true) return;
  const keep = new Set(r.map((p) => p.orig).filter(Boolean));
  PQ.list = PQ.list.filter((q) => !isParam(q.m) || keep.has(q.name));
  for (const p of r) {
    const q = PQ.list.find((x) => x.name === p.orig);
    if (q) { q.m = p.m; if (q.name !== p.name) renameQuery(q, p.name); }
    else PQ.list.push({ name: p.name, m: p.m, group: null, noload: true });
  }
  if (!PQ.list.some((q) => q.name === PQ.cur)) PQ.cur = PQ.list.length ? PQ.list[0].name : null;
  PQ.dirty = true; PQ.sel = 1e9; refresh();
}
/* function catalog of the engine (names, parameters, required count) for IntelliSense: name:required:p1,p2 */
const MCAT = Object.fromEntries("Q0|Date.Date:1:value|Time.Time:1:value|Logical.Not:1:logical|Python.Execute:1:script,arguments|R.Execute:1:script,arguments|Sqlite.Database:1:path,options|Sqlite.Tables:1:path,options|Binam.SuggestedTables:1:workbook|Binary.End:1:binary|Action.Type|Action.Sequence:1:actions|Action.Return:1:value|Action.Try:1:action|Action.DoNothing|ValueAction.Replace:2:target,source|ValueAction.NativeStatement:2:target,statement,parameters,options|ListAction.ParallelExecute:1:actions,concurrency|TableAction.InsertRows:2:table,rowsToInsert|TableAction.UpdateRows:2:table,columnUpdates|TableAction.DeleteRows:1:table|TableAction.Tee:2:table,actions|ValueAction.BeginTransaction:1:values|ValueAction.CommitTransaction:1:values|Action.View:2:action,handlers|Action.ViewFunction:1:function|Action.ViewError:1:errorRecord|List.NonNullCount:1:list|List.MatchesAll:2:list,condition|List.MatchesAny:2:list,condition|List.Range:2:list,offset,count|List.RemoveItems:2:list1,list2|List.ReplaceValue:4:list,oldValue,newValue,replacer|List.FindText:2:list,text|List.RemoveLastN:1:list,countOrCondition|List.RemoveFirstN:1:list,countOrCondition|Binary.View:2:binary,handlers|Binary.ViewFunction:1:function|Binary.ViewError:1:errorRecord|Table.ColumnCount:1:table|Table.AlternateRows:4:table,offset,skip,take|Table.InsertRows:3:table,offset,rows|Table.LastN:2:table,countOrCondition|Table.Last:1:table,default|Table.MatchesAllRows:2:table,condition|Table.MatchesAnyRows:2:table,condition|Table.Partition:4:table,column,groups,hash|Table.Range:2:table,offset,count|Table.RemoveRows:2:table,offset,count|Table.Repeat:2:table,count|Table.ReplaceRows:4:table,offset,count,rows|Table.ReverseRows:1:table|Table.HasColumns:2:table,columns|Table.PrefixColumns:2:table,prefix|Table.ColumnsOfType:2:table,listOfTypes|Table.AddColumn:3:table,newColumnName,columnGenerator,columnType|Table.DuplicateColumn:3:table,columnName,newColumnName,columnType|Table.FillUp:2:table,columns|Table.RemoveLastN:1:table,countOrCondition|Table.RemoveFirstN:1:table,countOrCondition|Table.ExpandListColumn:2:table,column|Table.ExpandTableColumn:3:table,column,columnNames,newColumnNames|Table.TransformRows:2:table,transform|Table.Transpose:1:table,columns|Table.DemoteHeaders:1:table|Table.ToRows:1:table|Table.ToColumns:1:table|Table.CombineColumnsToRecord:3:table,newColumnName,sourceColumns,options|Table.Contains:2:table,row,equationCriteria|Table.ContainsAll:2:table,rows,equationCriteria|Table.ContainsAny:2:table,rows,equationCriteria|Table.IsDistinct:1:table,comparisonCriteria|Table.PositionOf:2:table,row,occurrence,equationCriteria|Table.PositionOfAny:2:table,rows,occurrence,equationCriteria|Table.RemoveMatchingRows:2:table,rows,equationCriteria|Table.ReplaceMatchingRows:2:table,replacements,equationCriteria|Table.Max:2:table,comparisonCriteria,default|Table.MaxN:3:table,comparisonCriteria,countOrCondition|Table.Min:2:table,comparisonCriteria,default|Table.MinN:3:table,comparisonCriteria,countOrCondition|Table.FindText:2:table,text|Replacer.ReplaceValue:3:value,old,new|Replacer.ReplaceText:3:text,old,new|Table.ReplaceValue:5:table,oldValue,newValue,replacer,columnsToSearch|Table.IsEmpty:1:table|Table.SplitColumn:3:table,sourceColumn,splitter,columnNamesOrNumber,default,extraColumns|Table.CombineColumns:4:table,sourceColumns,combiner,column|Table.FirstValue:1:table,default|Table.AddRankColumn:3:table,newColumnName,comparisonCriteria,options|Table.View:2:table,handlers|Table.ViewFunction:1:function|Table.ViewError:1:errorRecord|Table.Schema:1:table|Type.TableSchema:1:tableType|Table.Profile:1:table,additionalAggregates|RelativePosition.Type|RelativePosition.FromStart|RelativePosition.FromEnd|Text.AfterDelimiter:2:text,delimiter,index|Text.BeforeDelimiter:2:text,delimiter,index|Text.BetweenDelimiters:3:text,startDelimiter,endDelimiter,startIndex,endIndex|Date.IsInPreviousDay:1:dateTime|Date.IsInPreviousNDays:2:dateTime,days|Date.IsInCurrentDay:1:dateTime|Date.IsInNextDay:1:dateTime|Date.IsInNextNDays:2:dateTime,days|Date.IsInPreviousWeek:1:dateTime|Date.IsInPreviousNWeeks:2:dateTime,weeks|Date.IsInCurrentWeek:1:dateTime|Date.IsInNextWeek:1:dateTime|Date.IsInNextNWeeks:2:dateTime,weeks|Date.IsInPreviousMonth:1:dateTime|Date.IsInPreviousNMonths:2:dateTime,months|Date.IsInCurrentMonth:1:dateTime|Date.IsInNextMonth:1:dateTime|Date.IsInNextNMonths:2:dateTime,months|Date.IsInPreviousQuarter:1:dateTime|Date.IsInPreviousNQuarters:2:dateTime,quarters|Date.IsInCurrentQuarter:1:dateTime|Date.IsInNextQuarter:1:dateTime|Date.IsInNextNQuarters:2:dateTime,quarters|Date.IsInPreviousYear:1:dateTime|Date.IsInPreviousNYears:2:dateTime,years|Date.IsInCurrentYear:1:dateTime|Date.IsInNextYear:1:dateTime|Date.IsInNextNYears:2:dateTime,years|Date.IsInYearToDate:1:dateTime|DateTime.IsInPreviousSecond:1:dateTime|DateTime.IsInPreviousNSeconds:2:dateTime,seconds|DateTime.IsInNextSecond:1:dateTime|DateTime.IsInNextNSeconds:2:dateTime,seconds|DateTime.IsInCurrentSecond:1:dateTime|DateTime.IsInPreviousMinute:1:dateTime|DateTime.IsInPreviousNMinutes:2:dateTime,minutes|DateTime.IsInNextMinute:1:dateTime|DateTime.IsInNextNMinutes:2:dateTime,minutes|DateTime.IsInCurrentMinute:1:dateTime|DateTime.IsInPreviousHour:1:dateTime|DateTime.IsInPreviousNHours:2:dateTime,hours|DateTime.IsInNextHour:1:dateTime|DateTime.IsInNextNHours:2:dateTime,hours|DateTime.IsInCurrentHour:1:dateTime|Date.MonthName:1:date,culture|Date.DayOfWeekName:1:date,culture|SqlExpression.SchemaFrom:1:schema|DirectQueryCapabilities.From:1:value|List.Count:1:list|List.Distinct:1:list,equationCriteria|List.FirstN:2:list,countOrCondition|List.IsEmpty:1:list|List.LastN:1:list,countOrCondition|List.Select:2:list,selection|List.Skip:1:list,countOrCondition|List.Sort:1:list,comparisonCriteria|List.Transform:2:list,transform|List.TransformMany:3:list,collectionTransform,resultTransform|Any.Type|None.Type|Expression.Constant:1:value|Expression.Evaluate:1:document,environment|Expression.Identifier:1:name|TextEncoding.Type|TextEncoding.Utf8|TextEncoding.Utf16|TextEncoding.Ascii|TextEncoding.Unicode|TextEncoding.BigEndianUnicode|TextEncoding.Windows|Culture.Current|Day.Type|Day.Sunday|Day.Monday|Day.Tuesday|Day.Wednesday|Day.Thursday|Day.Friday|Day.Saturday|Duration.Type|Duration.FromText:1:text|Duration.From:1:value|Duration.ToText:1:duration,format|Duration.ToRecord:1:duration|Duration.Days:1:duration|Duration.Hours:1:duration|Duration.Minutes:1:duration|Duration.Seconds:1:duration|Duration.TotalDays:1:duration|Duration.TotalHours:1:duration|Duration.TotalMinutes:1:duration|Duration.TotalSeconds:1:duration|JoinKind.Type|JoinKind.Inner|JoinKind.LeftOuter|JoinKind.RightOuter|JoinKind.FullOuter|JoinKind.LeftAnti|JoinKind.RightAnti|JoinKind.LeftSemi|JoinKind.RightSemi|MissingField.Type|MissingField.Error|MissingField.Ignore|MissingField.UseNull|GroupKind.Type|GroupKind.Global|GroupKind.Local|Number.E|Number.PI|RoundingMode.Type|RoundingMode.Up|RoundingMode.Down|RoundingMode.AwayFromZero|RoundingMode.TowardZero|RoundingMode.ToEven|Record.Type|Record.AddField:3:record,fieldName,value,delayed|Record.Field:2:record,field|Record.FieldCount:1:record|Record.FieldNames:1:record|Record.FieldOrDefault:2:record,field,defaultValue|Record.FieldValues:1:record|Record.FromTable:1:table|Record.HasFields:2:record,fields|Record.RemoveFields:2:record,fields,missingField|Record.RenameFields:2:record,renames,missingField|Record.ReorderFields:2:record,fieldOrder,missingField|Record.SelectFields:2:record,fields,missingField|Record.ToTable:1:record|Record.TransformFields:2:record,transformOperations,missingField|Record.Combine:1:records|Record.FromList:2:list,fields|Record.ToList:1:record|Precision.Type|Precision.Double|Precision.Decimal|Number.Type|Number.From:1:value,culture|Number.FromText:1:text,culture|Number.ToText:1:number,format,culture|Number.IsNaN:1:number|Number.NaN|Number.NegativeInfinity|Number.PositiveInfinity|Number.Epsilon|Number.BitwiseNot:1:number|Number.BitwiseOr:2:number1,number2|Number.BitwiseAnd:2:number1,number2|Number.BitwiseXor:2:number1,number2|Number.BitwiseShiftLeft:2:number1,number2|Number.BitwiseShiftRight:2:number1,number2|BinaryEncoding.Type|BinaryEncoding.Hex|BinaryEncoding.Base64|Binary.ApproximateLength:1:binary|Binary.Type|Binary.ToText:1:binary,encoding|Binary.From:1:value,encoding|Binary.FromText:1:text,encoding|Binary.ToList:1:binary|Binary.FromList:1:list|Binary.Combine:1:binaries|Binary.Length:1:binary|Binary.Buffer:1:binary|Binary.Compress:2:binary,compressionType|Binary.Decompress:2:binary,compressionType|Binary.InferContentType:1:source|Binary.Range:2:binary,offset,count|Binary.Split:2:binary,pageSize|Compression.Type|Compression.None|Compression.GZip|Compression.Deflate|Compression.Snappy|Compression.Brotli|Compression.LZ4|Compression.Zstandard|Byte.Type|Character.Type|Character.FromNumber:1:number|Character.ToNumber:1:character|Text.Type|Text.At:2:text,index|Text.From:1:value,culture|Text.Length:1:text|Text.Range:2:text,offset,count|Text.Middle:2:text,start,count|Text.Start:2:text,count|Text.End:2:text,count|Text.StartsWith:2:text,substring,comparer|Text.EndsWith:2:text,substring,comparer|Text.Contains:2:text,substring,comparer|Text.Clean:1:text|Text.PositionOf:2:text,substring,occurrence,comparer|Text.PositionOfAny:2:text,characters,occurrence|Text.Lower:1:text,culture|Text.Upper:1:text,culture|Text.Proper:1:text,culture|Text.Split:2:text,separator|Text.SplitAny:2:text,separators|Text.Combine:1:texts,separator|Text.Repeat:2:text,count|Text.Replace:3:text,old,new|Text.ReplaceRange:4:text,offset,count,newText|Text.Insert:3:text,offset,newText|Text.Remove:2:text,removeChars|Text.RemoveRange:2:text,offset,count|Text.Reverse:1:text|Text.Select:2:text,selectChars|Text.Trim:1:text,trim|Text.TrimStart:1:text,trim|Text.TrimEnd:1:text,trim|Text.PadStart:2:text,count,character|Text.PadEnd:2:text,count,character|Text.ToBinary:1:text,encoding,includeByteOrderMark|Text.ToList:1:text|Text.FromBinary:1:binary,encoding|Text.NewGuid:0:|Text.InferNumberType:1:text,culture|Text.Format:2:formatString,arguments,culture|Comparer.FromCulture:1:culture,ignoreCase|Comparer.Ordinal:2:x,y|Comparer.OrdinalIgnoreCase:2:x,y|Comparer.Equals:3:comparer,x,y|Date.FromText:1:text,options|Date.From:1:value,culture|Date.ToText:1:date,options,culture|Date.ToRecord:1:date|Date.Year:1:dateTime|Date.Month:1:dateTime|Date.Day:1:dateTime|Date.AddDays:2:dateTime,numberOfDays|Date.AddWeeks:2:dateTime,numberOfWeeks|Date.AddMonths:2:dateTime,numberOfMonths|Date.AddQuarters:2:dateTime,numberOfQuarters|Date.AddYears:2:dateTime,numberOfYears|Date.IsLeapYear:1:dateTime|Date.StartOfYear:1:dateTime|Date.StartOfQuarter:1:dateTime|Date.StartOfMonth:1:dateTime|Date.StartOfWeek:1:dateTime,firstDayOfWeek|Date.StartOfDay:1:dateTime|Date.EndOfYear:1:dateTime|Date.EndOfQuarter:1:dateTime|Date.EndOfMonth:1:dateTime|Date.EndOfWeek:1:dateTime,firstDayOfWeek|Date.EndOfDay:1:dateTime|Date.DayOfWeek:1:dateTime,firstDayOfWeek|Date.DayOfYear:1:dateTime|Date.DaysInMonth:1:dateTime|Date.QuarterOfYear:1:dateTime|Date.WeekOfMonth:1:dateTime,firstDayOfWeek|Date.WeekOfYear:1:dateTime,firstDayOfWeek|DateTime.FromText:1:text,options|DateTime.From:1:value,culture|DateTime.ToText:1:dateTime,options,culture|DateTime.ToRecord:1:dateTime|DateTime.Date:1:dateTime|DateTime.Time:1:dateTime|DateTime.AddZone:2:dateTime,timezoneHours,timezoneMinutes|DateTime.LocalNow:0:|DateTime.FixedLocalNow:0:|DateTime.FromFileTime:1:fileTime|DateTimeZone.FromText:1:text,options|DateTimeZone.From:1:value,culture|DateTimeZone.ToText:1:dateTimeZone,options,culture|DateTimeZone.ToRecord:1:dateTimeZone|DateTimeZone.ZoneHours:1:dateTimeZone|DateTimeZone.ZoneMinutes:1:dateTimeZone|DateTimeZone.LocalNow:0:|DateTimeZone.UtcNow:0:|DateTimeZone.FixedLocalNow:0:|DateTimeZone.FixedUtcNow:0:|DateTimeZone.ToLocal:1:dateTimeZone|DateTimeZone.ToUtc:1:dateTimeZone|DateTimeZone.SwitchZone:2:dateTimeZone,timezoneHours,timezoneMinutes|DateTimeZone.RemoveZone:1:dateTimeZone|DateTimeZone.FromFileTime:1:fileTime|Time.FromText:1:text,options|Time.From:1:value,culture|Time.ToText:1:time,options,culture|Time.ToRecord:1:time|Time.Hour:1:dateTime|Time.Minute:1:dateTime|Time.Second:1:dateTime|Time.StartOfHour:1:dateTime|Time.EndOfHour:1:dateTime|Function.Type|Function.From:2:functionType,function|Function.Invoke:2:function,args|Function.InvokeAfter:2:function,delay|Function.IsDataSource:1:function|Function.ScalarVector:2:scalarFunctionType,vectorFunction|Null.Type|Number.Abs:1:number|Number.Acos:1:number|Number.Asin:1:number|Number.Atan:1:number|Number.Atan2:2:y,x|Number.Combinations:2:setSize,combinationSize|Number.Cos:1:number|Number.Cosh:1:number|Number.Exp:1:number|Number.Factorial:1:number|Number.IntegerDivide:2:number1,number2,precision|Number.Log:1:number,base|Number.Log10:1:number|Number.Ln:1:number|Number.Mod:2:number,divisor,precision|Number.Permutations:2:setSize,permutationSize|Number.Power:2:number,power|Number.Random:0:|Number.RandomBetween:2:bottom,top|Number.Round:1:number,digits,roundingMode|Number.RoundDown:1:number,digits|Number.RoundUp:1:number,digits|Number.RoundTowardZero:1:number,digits|Number.RoundAwayFromZero:1:number,digits|Number.Sign:1:number|Number.Sin:1:number|Number.Sinh:1:number|Number.Sqrt:1:number|Number.Tan:1:number|Number.Tanh:1:number|Number.IsEven:1:number|Number.IsOdd:1:number|List.Type|List.Contains:2:list,value,equationCriteria|List.Difference:2:list1,list2,equationCriteria|List.First:1:list,defaultValue|List.Generate:3:initial,condition,next,selector|List.Intersect:1:lists,equationCriteria|List.IsDistinct:1:list,equationCriteria|List.Last:1:list,defaultValue|List.RemoveMatchingItems:2:list1,list2,equationCriteria|List.RemoveNulls:1:list|List.Repeat:2:list,count|List.ReplaceMatchingItems:2:list,replacements,equationCriteria|List.Reverse:1:list|List.Single:1:list|List.SingleOrDefault:1:list,default|List.Union:1:lists,equationCriteria|List.Accumulate:3:list,seed,accumulator|List.Buffer:1:list|List.Combine:1:lists|List.ContainsAll:2:list,values,equationCriteria|List.ContainsAny:2:list,values,equationCriteria|List.InsertRange:3:list,index,values|List.Max:1:list,default,comparisonCriteria,includeNulls|List.MaxN:2:list,countOrCondition,comparisonCriteria,includeNulls|List.Min:1:list,default,comparisonCriteria,includeNulls|List.MinN:2:list,countOrCondition,comparisonCriteria,includeNulls|List.PositionOf:2:list,value,occurrence,equationCriteria|List.PositionOfAny:2:list,values,occurrence,equationCriteria|List.Positions:1:list|List.RemoveRange:2:list,index,count|List.ReplaceRange:4:list,index,count,replaceWith|List.Alternate:2:list,count,repeatInterval,offset|List.Zip:1:lists|List.Split:2:list,pageSize|List.Average:1:list,precision|List.Covariance:2:numberList1,numberList2|List.Median:1:list,comparisonCriteria|List.Mode:1:list,equationCriteria|List.Modes:1:list,equationCriteria|List.Percentile:2:list,percentiles,options|List.Product:1:numbersList,precision|List.Sum:1:list,precision|List.StandardDeviation:1:numbersList|List.Numbers:2:start,count,increment|List.Times:3:start,count,step|List.Dates:3:start,count,step|List.DateTimes:3:start,count,step|List.DateTimeZones:3:start,count,step|List.Durations:3:start,count,step|List.Random:1:count,seed|Error.Record:1:reason,message,detail,parameters,errorCode|Value.Equals:2:value1,value2,precision|Value.NullableEquals:2:value1,value2,precision|Value.Compare:2:value1,value2,precision|Value.Type:1:value|Value.ReplaceType:2:value,type|Value.RemoveMetadata:1:value,metaValue|Value.ReplaceMetadata:2:value,metaValue|Value.Metadata:1:value|Value.FromText:1:text,culture|Value.Add:2:value1,value2,precision|Value.Subtract:2:value1,value2,precision|Value.Multiply:2:value1,value2,precision|Value.Divide:2:value1,value2,precision|Value.As:2:value,type|Value.Is:2:value,type|Value.NativeQuery:2:target,query,parameters,options|Value.Expression:1:value|Value.Optimize:1:value|Value.Alternates:1:alternates|Value.Versions:1:value|Value.VersionIdentity:1:value|Value.ViewFunction:1:function|Value.ViewError:1:errorRecord|Type.Type|Type.ForRecord:2:fields,open|Type.ForFunction:2:signature,min|Type.NonNullable:1:type|Type.IsNullable:1:type|Type.ListItem:1:type|Type.OpenRecord:1:type|Type.ClosedRecord:1:type|Type.IsOpenRecord:1:type|Type.RecordFields:1:type|Type.FunctionParameters:1:type|Type.FunctionRequiredParameters:1:type|Type.FunctionReturn:1:type|Type.Is:2:type1,type2|Type.Union:1:types|Type.Facets:1:type|Type.ReplaceFacets:2:type,facets|Logical.Type|Logical.FromText:1:text|Logical.From:1:value|Logical.ToText:1:logicalValue|List.AllTrue:1:list|List.AnyTrue:1:list|Order.Type|Order.Ascending|Order.Descending|Occurrence.Type|Occurrence.All|Occurrence.First|Occurrence.Last|Int8.Type|Int16.Type|Int32.Type|Int64.Type|Single.Type|Double.Type|Decimal.Type|Currency.Type|Percentage.Type|Guid.Type|Uri.Type|Password.Type|Certificate.Type|Byte.From:1:value,culture,roundingMode|Int8.From:1:value,culture,roundingMode|Int16.From:1:value,culture,roundingMode|Int32.From:1:value,culture,roundingMode|Int64.From:1:value,culture,roundingMode|Single.From:1:value,culture|Double.From:1:value,culture|Decimal.From:1:value,culture|Currency.From:1:value,culture,roundingMode|Percentage.From:1:value,culture|Guid.From:1:value|Date.Type|DateTime.Type|DateTimeZone.Type|Time.Type|PercentileMode.Type|PercentileMode.ExcelInc|PercentileMode.ExcelExc|PercentileMode.SqlDisc|PercentileMode.SqlCont|TimeZone.Current|BufferMode.Type|BufferMode.Eager|BufferMode.Delayed|Progress.DataSourceProgress:0:|Value.Firewall:1:key|AccessControlEntry.Type|AccessControlEntry.ConditionContextType|AccessControlEntry.ConditionToIdentities:2:identityProvider,condition|AccessControlKind.Type|AccessControlKind.Allow|AccessControlKind.Deny|IdentityProvider.Type|IdentityProvider.Default:0:|Identity.Type|Identity.From:2:identityProvider,value|Identity.IsMemberOf:2:identity,collection|ByteOrder.Type|ByteOrder.LittleEndian|ByteOrder.BigEndian|Occurrence.Optional|Occurrence.Required|Occurrence.Repeating|BinaryOccurrence.Type|BinaryOccurrence.Optional|BinaryOccurrence.Required|BinaryOccurrence.Repeating|BinaryFormat.SignedInteger16:1:binary|BinaryFormat.SignedInteger32:1:binary|BinaryFormat.SignedInteger64:1:binary|BinaryFormat.UnsignedInteger16:1:binary|BinaryFormat.UnsignedInteger32:1:binary|BinaryFormat.UnsignedInteger64:1:binary|BinaryFormat.Single:1:binary|BinaryFormat.Double:1:binary|BinaryFormat.Decimal:1:binary|BinaryFormat.7BitEncodedUnsignedInteger:1:binary|BinaryFormat.7BitEncodedSignedInteger:1:binary|BinaryFormat.Byte:1:binary|BinaryFormat.Binary:0:length|BinaryFormat.Record:1:record|BinaryFormat.List:1:binaryFormat,countOrCondition|BinaryFormat.Text:1:length,encoding|BinaryFormat.Transform:2:binaryFormat,function|BinaryFormat.Length:2:binaryFormat,length|BinaryFormat.Choice:2:binaryFormat,chooseFunction,type,combineFunction|BinaryFormat.ByteOrder:2:binaryFormat,byteOrder|BinaryFormat.Group:2:binaryFormat,group,extra,lastKey|BinaryFormat.Null:1:binary|Cube.DisplayFolders:1:cube|Cube.Dimensions:1:cube|Cube.Measures:1:cube|Cube.ReplaceDimensions:2:cube,dimensions|Cube.Transform:2:cube,transforms|Cube.AddMeasureColumn:3:cube,column,measureSelector|Cube.AddAndExpandDimensionColumn:3:cube,dimensionSelector,attributeNames,newColumnNames|Cube.CollapseAndRemoveColumns:2:cube,columnNames|Cube.AttributeMemberId:1:attribute|Cube.AttributeMemberProperty:2:attribute,propertyName|Cube.PropertyKey:1:property|Cube.MeasureProperty:2:measure,propertyName|Cube.Properties:1:cube|Cube.MeasureProperties:1:cube|Cube.Parameters:1:cube|Cube.ApplyParameter:2:cube,parameter,arguments|Diagnostics.Trace:3:traceLevel,message,value,delayed|Diagnostics.ActivityId:0:|Diagnostics.CorrelationId:0:|TraceLevel.Type|TraceLevel.Critical|TraceLevel.Error|TraceLevel.Warning|TraceLevel.Information|TraceLevel.Verbose|Excel.Workbook:1:workbook,useHeaders,delayTypes|Excel.ShapeTable:1:table,options|Graph.Nodes:1:graph|Json.Document:1:jsonText,encoding|Json.FromValue:1:value,encoding|Value.Lineage:1:value|Value.Traits:1:value|Csv.Document:1:source,columns,delimiter,extraValues,encoding|Lines.FromText:1:text,quoteStyle,includeLineSeparators|Lines.FromBinary:1:binary,quoteStyle,includeLineSeparators,encoding|Lines.ToText:1:lines,lineSeparator|Lines.ToBinary:1:lines,lineSeparator,encoding,includeByteOrderMark|Table.FromList:1:list,splitter,columns,default,extraValues|Table.ToList:1:table,combiner|Splitter.SplitByNothing:0:|Splitter.SplitTextByCharacterTransition:2:before,after|Splitter.SplitTextByDelimiter:1:delimiter,quoteStyle,csvStyle|Splitter.SplitTextByRanges:1:ranges,startAtEnd|Splitter.SplitTextByWhitespace:0:quoteStyle|Splitter.SplitTextByEachDelimiter:1:delimiters,quoteStyle,startAtEnd|Splitter.SplitTextByAnyDelimiter:1:delimiters,quoteStyle,startAtEnd|Splitter.SplitTextByPositions:1:positions,startAtEnd|Splitter.SplitTextByRepeatedLengths:1:length,startAtEnd|Splitter.SplitTextByLengths:1:lengths,startAtEnd|Combiner.CombineTextByDelimiter:1:delimiter,quoteStyle|Combiner.CombineTextByEachDelimiter:1:delimiters,quoteStyle|Combiner.CombineTextByRanges:1:ranges,template|Combiner.CombineTextByPositions:1:positions,template|Combiner.CombineTextByLengths:1:lengths,template|ExtraValues.Type|ExtraValues.List|ExtraValues.Ignore|ExtraValues.Error|QuoteStyle.Type|QuoteStyle.None|QuoteStyle.Csv|CsvStyle.Type|CsvStyle.QuoteAlways|CsvStyle.QuoteAfterDelimiter|Module.Versions:0:|Table.FromValue:1:value,options|Embedded.Value:2:value,path|Table.ConformToPageReader:2:table,shapingFunction|List.ConformToPageReader:1:list,options|RData.FromBinary:1:stream|SqlExpression.ToExpression:2:sql,environment|LimitClauseKind.Type|LimitClauseKind.None|LimitClauseKind.Top|LimitClauseKind.Limit|LimitClauseKind.LimitOffset|LimitClauseKind.AnsiSql2008|Table.Type|Table.ColumnNames:1:table|Tables.GetRelationships:1:tables,dataColumn|Table.FromColumns:1:lists,columns|Table.FromPartitions:2:partitionColumn,partitions,partitionColumnType|Table.PartitionValues:1:table|Table.FromRows:1:rows,columns|Table.PromoteHeaders:1:table,options|Table.RowCount:1:table|Table.ApproximateRowCount:1:table|Table.ToRecords:1:table|Table.FromRecords:1:records,columns,missingField|Table.Keys:1:table|Table.AddKey:3:table,columns,isPrimary|Table.ReplaceKeys:2:table,keys|Table.PartitionKey:1:table|Table.ReplacePartitionKey:2:table,partitionKey|Type.TableColumn:2:tableType,column|Type.TableRow:1:table|Type.TableKeys:1:tableType|Type.AddTableKey:3:table,columns,isPrimary|Type.ReplaceTableKeys:2:tableType,keys|Type.TablePartitionKey:1:tableType|Type.ReplaceTablePartitionKey:2:tableType,partitionKey|Table.Column:2:table,column|Table.SelectColumns:2:table,columns,missingField|Table.SelectRows:2:table,condition|Table.RenameColumns:2:table,renames,missingField|Table.TransformColumnNames:2:table,nameGenerator,options|Table.ReorderColumns:2:table,columnOrder,missingField|Table.Skip:1:table,countOrCondition|Table.First:1:table,default|Table.FirstN:2:table,countOrCondition|Table.RemoveColumns:2:table,columns,missingField|Table.Group:3:table,key,aggregatedColumns,groupKind,comparer|Table.Join:4:table1,key1,table2,key2,joinKind,joinAlgorithm,keyEqualityComparers|Table.AddJoinColumn:5:table1,key1,table2,key2,newColumnName|Table.NestedJoin:5:table1,key1,table2,key2,newColumnName,joinKind,keyEqualityComparers|Table.AddIndexColumn:2:table,newColumnName,initialValue,increment,columnType|Table.FillDown:2:table,columns|Table.ClearDown:2:table,columns|Table.TransformColumns:2:table,transformOperations,defaultTransformation,missingField|Table.TransformColumnTypes:2:table,typeTransformations,culture|Table.Sort:2:table,comparisonCriteria|Table.Distinct:1:table,equationCriteria|Table.ExpandRecordColumn:3:table,column,fieldNames,newColumnNames|Table.AggregateTableColumn:3:table,column,aggregations|Table.SingleRow:1:table|Table.Combine:1:tables,columns|Table.Pivot:4:table,pivotValues,attributeColumn,valueColumn,aggregationFunction|Table.Unpivot:4:table,pivotColumns,attributeColumn,valueColumn|Table.UnpivotOtherColumns:4:table,pivotColumns,attributeColumn,valueColumn|Table.SelectRowsWithErrors:1:table,columns|Table.RemoveRowsWithErrors:1:table,columns|Table.ReplaceErrorValues:2:table,errorReplacement|Table.ReplaceRelationshipIdentity:2:value,identity|Table.FilterWithDataTable:2:table,dataTableIdentifier|Table.Split:2:table,pageSize|Table.SplitAt:2:table,count|Table.Buffer:1:table,options|Table.StopFolding:1:table|Function.InvokeWithErrorContext:2:function,context|Table.WithErrorContext:2:value,context|Action.WithErrorContext:2:action,context|JoinAlgorithm.Type|JoinAlgorithm.Dynamic|JoinAlgorithm.PairwiseHash|JoinAlgorithm.SortMerge|JoinAlgorithm.LeftHash|JoinAlgorithm.RightHash|JoinAlgorithm.LeftIndex|JoinAlgorithm.RightIndex|JoinSide.Type|JoinSide.Left|JoinSide.Right|RowExpression.From:1:function|RowExpression.Row|RowExpression.Column:1:columnName|ItemExpression.From:1:function|ItemExpression.Item|RankKind.Type|RankKind.Competition|RankKind.Dense|RankKind.Ordinal|Uri.Combine:2:baseUri,relativeUri|Uri.Parts:1:absoluteUri|Uri.BuildQueryString:1:query|Uri.EscapeDataString:1:data|Variable.Value:1:identifier|Variable.ValueOrDefault:1:identifier,defaultValue|Xml.Document:1:contents,encoding|Xml.Tables:1:contents,options,encoding|Access.Database:1:database,options|ActiveDirectory.Domains:0:forestRootDomainName|AdobeAnalytics.Cubes:0:options|AdoDotNet.Query:3:providerName,connectionString,query,options|AdoDotNet.DataSource:2:providerName,connectionString,options|AnalysisServices.Databases:1:server,options|AnalysisServices.Database:2:server,database,options|AzureStorage.Blobs:1:account,options|AzureStorage.BlobContents:1:url,options|AzureStorage.DataLake:1:endpoint,options|AzureStorage.DataLakeContents:1:url,options|AzureStorage.Tables:1:account,options|Cdpa.Database:1:tenantUri|Informix.Database:2:server,database,options|DB2.Database:2:server,database,options|Essbase.Cubes:1:url,options|Excel.CurrentWorkbook:0:|Exchange.Contents:0:mailboxAddress|File.Contents:1:path,options|Folder.Contents:1:path,options|Folder.Files:1:path,options|GoogleAnalytics.Accounts:0:options|Hdfs.Contents:1:url|Hdfs.Files:1:url|HdInsight.Files:2:account,containerName|HdInsight.Contents:1:account|HdInsight.Containers:1:account|Web.Page:1:html|MQ.Queue:4:server,queuemanager,channel,queue,options|MySQL.Database:2:server,database,options|OData.Feed:1:serviceUri,headers,options|ODataOmitValues.Type|ODataOmitValues.Nulls|Odbc.Query:2:connectionString,query,options|Odbc.DataSource:1:connectionString,options|Odbc.InferOptions:1:connectionString|OleDb.Query:2:connectionString,query,options|OleDb.DataSource:1:connectionString,options|Excel.RichDocument|PowerPoint.Presentation|Office.InferChartPropertiesGenerator|Oracle.Database:1:server,options|PostgreSQL.Database:2:server,database,options|Salesforce.Data:0:loginUrl,options|Salesforce.Reports:0:loginUrl,options|SapBusinessWarehouse.Cubes:3:server,systemNumberOrSystemId,clientId,optionsOrLogonGroup,options|SapBusinessWarehouseExecutionMode.Type|SapBusinessWarehouseExecutionMode.DataStream|SapBusinessWarehouseExecutionMode.BasXml|SapBusinessWarehouseExecutionMode.BasXmlGzip|SapHana.Database:1:server,options|SapHanaRangeOperator.Type|SapHanaRangeOperator.GreaterThan|SapHanaRangeOperator.LessThan|SapHanaRangeOperator.GreaterThanOrEquals|SapHanaRangeOperator.LessThanOrEquals|SapHanaRangeOperator.Equals|SapHanaRangeOperator.NotEquals|SapHanaDistribution.Type|SapHanaDistribution.Off|SapHanaDistribution.Connection|SapHanaDistribution.Statement|SapHanaDistribution.All|SharePoint.Contents:1:url,options|SharePoint.Files:1:url,options|SharePoint.Tables:1:url,options|Geography.FromWellKnownText:1:input|Geography.ToWellKnownText:1:input,omitSRID|GeographyPoint.From:2:longitude,latitude,z,m,srid|Geometry.FromWellKnownText:1:input|Geometry.ToWellKnownText:1:input,omitSRID|GeometryPoint.From:2:x,y,z,m,srid|Sql.Database:2:server,database,options|Sql.Databases:1:server,options|Sybase.Database:2:server,database,options|Teradata.Database:1:server,options|Web.Contents:1:url,options|Web.Headers:1:url,options|Soda.Feed:1:url|WebMethod.Type|WebMethod.Delete|WebMethod.Get|WebMethod.Head|WebMethod.Patch|WebMethod.Post|WebMethod.Put|WebAction.Request:2:method,url,options|Web.BrowserContents:1:url,options|Cdm.Contents:1:table|DeltaLake.Table:1:directory,options|DeltaLake.Metadata:1:table|Table.AddFuzzyClusterColumn:3:table,columnName,newColumnName,options|Table.FuzzyGroup:3:table,key,aggregatedColumns,options|Table.FuzzyJoin:4:table1,key1,table2,key2,joinKind,joinOptions|Table.FuzzyNestedJoin:5:table1,key1,table2,key2,newColumnName,joinKind,joinOptions|Html.Table:2:html,columnNameSelectorPairs,options|Parquet.Document:1:binary,options|Parquet.Metadata:1:binary|Pdf.Tables:1:pdf,options".split("|").map((e) => { const [n, r, p] = e.split(":"); return [n, { req: r === undefined ? null : +r, p: p === undefined ? null : p ? p.split(",") : [] }]; }));

/* ================= M editor: syntax colours + IntelliSense (function list from the engine catalog) ================= */
const MKIND = { cm: "c", str: "s", qid: "q" };
const MSPECIAL = /^#(table|date|datetime|datetimezone|time|duration|shared|sections|binary|infinity|nan)$/;
function hlM(src) {
  let out = "";
  for (const t of mTok(src)) {
    const x = src.slice(t.s, t.e), e = pe(x);
    let c = MKIND[t.k] || "";
    if (t.k === "id") c = MKW.has(x) || MSPECIAL.test(x) ? "k" : /^[0-9]/.test(x) ? "n" : MCAT[x] ? "f" : "";
    out += c ? `<i class="m${c}">${e}</i>` : e;
  }
  return out + "\n";
}
const MHASH = { "#table": "columns,rows", "#date": "year,month,day", "#time": "hour,minute,second", "#datetime": "year,month,day,hour,minute,second", "#datetimezone": "year,month,day,hour,minute,second,offsetHours,offsetMinutes", "#duration": "days,hours,minutes,seconds", "#binary": "value", "#shared": "", "#sections": "", "#infinity": "", "#nan": "" };
for (const [n, p] of Object.entries(MHASH)) MCAT[n] = { req: p ? p.split(",").length : null, p: p ? p.split(",") : null };
const MTYPES = "any anynonnull binary date datetime datetimezone duration function list logical none null number record table text time type".split(" ");
const sigText = (n, active = -1) => {
  const f = MCAT[n];
  if (!f || !f.p) return n;
  return h("span", {}, n + "(", ...f.p.flatMap((p, i) => [i ? ", " : "", h("span", { class: i === active ? "act cur" : "" }, i >= (f.req ?? f.p.length) ? `[${p}]` : p)]), ")");
};
/* suggestions of M at a caret; o: { cols(): columns in reach, names(): steps and queries } (the popup is in suggest.js) */
function mContext(v, p, force, o) {
  const toks = mTok(v), txt = (t) => v.slice(t.s, t.e), cur = toks.find((t) => t.s < p && p <= t.e);
  const shut = (t) => /^#?"(?:[^"]|"")*"$/.test(txt(t)); /* has its closing quote */
  if (cur && cur.k === "cm" && (p < cur.e || txt(cur).startsWith("//") || !txt(cur).endsWith("*/") || cur.e - cur.s < 4)) return null;
  if (cur && cur.k === "str" && (p < cur.e || !shut(cur))) return null;
  if (cur && cur.k === "id" && /[0-9]/.test(v[cur.s])) return null;
  const qid = cur && cur.k === "qid" && (p < cur.e || !shut(cur)), word = cur && cur.k === "id", held = qid || word, from = held ? cur.s : p;
  const sig = toks.filter((t) => t.k !== "ws" && t.k !== "cm"), before = sig.filter((t) => t.e <= from), last = before[before.length - 1], lt = last ? txt(last) : "";
  const q = qid ? v.slice(Math.min(p, cur.s + 2), p) : word ? v.slice(cur.s, p) : "";
  const whole = qid ? mDecode(txt(cur)) : word ? txt(cur) : "", fw = AC.fold(whole);
  const fin = (items, soft) => ({ from, soft, items: AC.rank(items, q).map((it) => ({ ...it, to: held && p < cur.e && (qid ? shut(cur) && !/[,=()\n]/.test(v.slice(p, cur.e - 1)) : AC.fold(it.l).startsWith(fw)) ? cur.e : p })) });
  /* [ … : a field of the row or record */
  let br = null;
  for (let i = before.length - 1; i >= 0; i--) { const x = txt(before[i]); if (/^[\](){},=]$/.test(x)) break; if (x === "[") { br = before[i]; break; } }
  if (br) {
    /* column names may have spaces without quotes: the whole text since the bracket is the filter */
    const k = v.slice(p).match(/^[^\[\](){},="\n]*\]/), a = br.e, f = qid ? q : v.slice(a, p).trimStart();
    return { from: a, soft: false, items: AC.rank(o.cols().map((c) => ({ l: c, k: "col", d: "Columna", ins: mId(c) + "]" })), f).map((it) => ({ ...it, to: k ? p + k[0].length : p })) };
  }
  const defs = [];
  sig.forEach((t, i) => {
    if ((t.k !== "id" && t.k !== "qid") || t === cur || /[0-9]/.test(v[t.s]) || MKW.has(txt(t))) return;
    const nx = sig[i + 1], op = nx ? txt(nx) : "";
    if (op === "=" && !(sig[i - 1] && /^[\[]$/.test(txt(sig[i - 1])))) defs.push(mDecode(txt(t)));
    else if (/^[,)]$/.test(op) || op === "as") { let j = i, d = 0; while (j < sig.length && !(txt(sig[j]) === ")" && d === 0)) { if (txt(sig[j]) === "(") d++; if (txt(sig[j]) === ")") d--; j++; } if (sig[j + 1] && (txt(sig[j + 1]) === "=>" || (txt(sig[j + 1]) === "=" && sig[j + 2] && txt(sig[j + 2]) === ">"))) defs.push(mDecode(txt(t))); }
  });
  const ids = [...new Set([...defs, ...o.names()])].map((n) => ({ l: n, k: "var", d: "Paso o consulta", ins: mId(n) }));
  if (qid) return fin(ids.map((x) => ({ ...x, ins: '#"' + x.l.replace(/"/g, '""') + '"' })));
  if (lt === "type" || lt === "as" || lt === "nullable" || lt === "is") { const ty = MTYPES.concat(lt === "nullable" ? [] : "nullable").map((t) => ({ l: t, k: "kw", d: "Tipo", ins: t })); if (!q || AC.rank(ty, q).length) return fin(ty, !q); }
  const kws = [...MKW].map((x) => ({ l: x, k: "kw", d: "Palabra clave", ins: x }));
  const starts = !last || (last.k === "op" && !/^[)\]}]$/.test(lt)) || (last.k === "id" && MKW.has(lt) && !/^(true|false|null)$/.test(lt));
  if (!q && !force && (!starts || !v.trim())) return null;
  const fns = Object.keys(MCAT).map((n) => ({ l: n, m: [n, n.split(".").pop()], k: MCAT[n].p ? "fn" : "const", d: MCAT[n].p ? tr("Función") : "Constante", tip: MCAT[n].p ? n + "(" + MCAT[n].p.join(", ") + ")" : n, ins: n }));
  return fin([...ids, ...kws, ...fns], !q);
}
function mSignature(v, p) {
  const st = [], toks = mTok(v.slice(0, p)).filter((t) => t.k !== "ws" && t.k !== "cm");
  toks.forEach((t, i) => {
    if (t.k !== "op") return;
    const x = v.slice(t.s, t.e), pv = toks[i - 1];
    if (/^[(\[{]$/.test(x)) st.push({ fn: x === "(" && pv && pv.k === "id" ? v.slice(pv.s, pv.e) : null, a: 0 }); else if (/^[)\]}]$/.test(x)) st.pop(); else if (x === "," && st.length) st[st.length - 1].a++;
  });
  const top = st.filter((c) => MCAT[c.fn] && MCAT[c.fn].p).pop();
  if (!top) return null;
  const f = MCAT[top.fn];
  return [h("div", { class: "dx-sg" }, sigText(top.fn, top.a)), h("div", { class: "dx-sd" }, tr("{0} parámetro{1}, {2} obligatorio{3}", f.p.length, f.p.length === 1 ? "" : "s", f.req ?? 0, f.req === 1 ? "" : "s"))];
}
/* suggestions on any textarea that takes M */
const mSuggest = (ta, o = {}) => {
  const q = { cols: () => (PQ.run && colNames()) || [], names: () => [...PQ.steps.map((s) => s.name), ...PQ.list.map((x) => x.name)], ...o };
  return AC.attach(ta, { context: (v, p, force) => mContext(v, p, force, q), signature: mSignature, off: () => PQ.opts.intellisense === false, host: o.host, cls: { ac: "pq-ac", it: "pq-aci", sig: "pq-sigtip" } });
};
function mEditor(text, o = {}) {
  const pre = h("pre", { class: "pq-hlp", "aria-hidden": "true" }), ta = h("textarea", { class: "pq-hlt", spellcheck: false, wrap: "off", "aria-label": o.label || tr("Editor de M") }, text);
  const gut = h("div", { class: "pq-gut", "aria-hidden": "true" }), body = h("div", { class: "pq-hlb" }, pre, ta);
  const el = h("div", { class: "pq-hl" + (o.wrap ? " wrap" : "") }, gut, body);
  const api = { el, ta, lines: !!o.lines, onchange: null };
  const paint = () => {
    pre.innerHTML = hlM(ta.value);
    const n = ta.value.split("\n").length;
    gut.hidden = !api.lines; gut.textContent = Array.from({ length: n }, (_, i) => i + 1).join("\n");
    pre.style.transform = `translate(${-ta.scrollLeft}px, ${-ta.scrollTop}px)`; gut.style.transform = `translateY(${-ta.scrollTop}px)`;
  };
  const sg = mSuggest(ta, { host: el, names: () => PQ.list.map((q) => q.name) });
  api.paint = paint; api.suggest = () => sg.complete({ force: true }); api.set = (v) => { ta.value = v; paint(); };
  ta.addEventListener("input", () => { paint(); api.onchange && api.onchange(); });
  ta.addEventListener("scroll", paint);
  ta.addEventListener("keydown", (e) => { if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey) { e.preventDefault(); AC.replace(ta, ta.selectionStart, ta.selectionEnd, "    "); sg.hide(); } });
  paint();
  return api;
}
async function advancedEditor() {
  const q = curQ();
  if (!q) return;
  const o = PQ.adv || (PQ.adv = { lines: false, ws: false, wrap: false });
  const ed = mEditor(q.m, { lines: o.lines, wrap: o.wrap }), st = h("div", { class: "pq-syn", role: "status" });
  let t;
  const check = async () => {
    try { await api("POST", "/api/m/run", { m: ed.ta.value, limit: 0, queries: others() }); st.className = "pq-syn ok"; st.replaceChildren(ico("qcheck", 16), tr("No se han detectado errores de sintaxis.")); }
    catch (e) { st.className = "pq-syn bad"; st.replaceChildren(ico("qwarn", 16), e.message); }
  };
  ed.onchange = () => { clearTimeout(t); t = setTimeout(check, 500); };
  const optBtn = h("button", { class: "ghost pq-advopt", "aria-haspopup": "menu", onclick: () => popAt(optBtn, [{ l: tr("Mostrar números de línea"), on: o.lines, fn: () => { o.lines = !o.lines; ed.lines = o.lines; ed.paint(); } }, { l: tr("Habilitar ajuste de línea"), on: o.wrap, fn: () => { o.wrap = !o.wrap; ed.el.classList.toggle("wrap", o.wrap); ed.ta.wrap = o.wrap ? "soft" : "off"; ed.paint(); } }]) }, tr("Opciones de presentación "), ico("caret", 9));
  check();
  const r = await pqDlg("Editor avanzado", h("div", { class: "pq-adwrap" }, h("div", { class: "pq-adh" }, h("h2", {}, q.name), h("span", { class: "grow" }), optBtn, h("a", { class: "pq-help", href: "https://learn.microsoft.com/powerquery-m/", target: "_blank", rel: "noopener", title: tr("Referencia del lenguaje M"), "aria-label": tr("Ayuda sobre el lenguaje M") }, "?")), ed.el, st),
    { wide: true, cls: "pq-advd no-enter-all", ok: tr("Listo"), onok: () => ed.ta.value });
  if (r !== null && r !== true && r !== q.m) await commit(r, 1e9);
}
async function queryProps() {
  const q = curQ();
  if (!q) return;
  const v = await form("Propiedades de la consulta", [{ id: "n", label: tr("Nombre"), value: q.name }, { id: "g", label: tr("Grupo"), type: "select", options: [["", tr("(ninguno)")], ...groupNames().map((g) => [g, g])], value: q.group || "" }, { id: "l", label: tr("Habilitar carga en el informe"), type: "check", value: !q.noload && !isParam(q.m) }],
    { check: (x) => (!x.n.trim() ? "Escribe un nombre" : "") });
  if (!v) return;
  q.noload = !v.l; q.group = v.g || null; PQ.dirty = true;
  renameQuery(q, v.n.trim()); renderQueries(); renderRight();
}
async function stepSettings(i) {
  const s = PQ.steps[i];
  const v = await form("Configuración del paso", [{ id: "n", label: tr("Nombre del paso"), value: s.name }, { id: "e", label: tr("Fórmula (M)"), type: "textarea", m: true, value: s.expr, rows: 6 }], { wide: true, check: (x) => (!x.n.trim() ? "Escribe un nombre" : !x.e.trim() ? tr("Escribe una fórmula") : x.n !== s.name && PQ.steps.some((z) => z.name === x.n) ? "Ya existe un paso con ese nombre" : "") });
  if (!v) return;
  await mutate((p) => { p.steps[i].expr = v.e.replace(/^\s*=\s*/, "").trim(); if (v.n !== s.name) { const old = s.name; p.steps[i].name = v.n; p.steps.forEach((z, k) => { if (k !== i) z.expr = renameIn(z.expr, old, v.n); }); p.result = renameIn(p.result, old, v.n); } }, i);
}

/* ================= apply / close ================= */
async function applyAll(close) {
  const qe = encodeURIComponent;
  try {
    const saved = ((S.model && S.model.queries) || []).map((q) => q.name);
    for (const n of saved) if (!PQ.list.some((q) => q.name === n)) { await api("DELETE", "/api/queries?name=" + qe(n)); if (S.model.tables.some((t) => t.name === n)) await api("DELETE", "/api/table?keep_query=1&name=" + qe(n)); }
    for (const q of PQ.list) { if ((q.noload || isParam(q.m)) && S.model.tables.some((t) => t.name === q.name)) await api("DELETE", "/api/table?keep_query=1&name=" + qe(q.name)); await api("POST", "/api/queries", { name: q.name, m: q.m, group: q.group, noload: q.noload, load: false, ...(q.storage ? { storage: q.storage } : {}) }); }
    const newExcelTables = PQ.list.filter(q => !q.noload && !saved.includes(q.name) && /Excel\.Workbook\s*\(/i.test(q.m)).map(q => q.name);
    S.model = await api("POST", "/api/queries/refresh", newExcelTables.length ? { newExcelTables } : undefined); if (typeof renderLoadBand === "function") renderLoadBand();
    const notes = loadNotes(S.model);
    PQ.dirty = false;
    if (typeof renderFields === "function") renderFields();
    toast([close ? tr("Consultas aplicadas al modelo") : "Cambios aplicados", ...notes].join("\n"), notes.length > 0);
    if (close) setView("report");
    return true;
  } catch (e) { toast(tr("No se pudieron aplicar los cambios: ") + e.message, true); return false; }
}
/* lo que la última carga dejó sin cargar: celdas con error y consultas sin columnas */
function loadNotes(model) {
  return [
    ...(model.loadErrors || []).map((e) => (e.errors === 1 ? tr("{0}: 1 error. La celda con error queda en blanco.", e.table) : tr("{0}: {1} errores. Las celdas con error quedan en blanco.", e.table, e.errors))),
    ...(model.emptyQueries || []).map((n) => tr("{0}: la consulta no devuelve ninguna columna; no se carga.", n)),
  ];
}
async function closeEditor() {
  if (PQ.dirty) {
    let discard = false, later = false;
    const d = h("button", { "data-discard": "1", onclick: (e) => { discard = true; e.target.closest(".pq-back").querySelector("[data-ok]").click(); } }, tr("Descartar"));
    const nw = h("button", { "data-later": "1", id: "pq-later", onclick: (e) => { later = true; e.target.closest(".pq-back").querySelector("[data-ok]").click(); } }, tr("Ahora no"));
    const r = await pqDlg(tr("Cerrar el Editor de Binam Queries"), h("p", { class: "pq-msg" }, tr("Hay cambios sin aplicar en las consultas. ¿Quieres aplicarlos al modelo antes de cerrar?")), { ok: "Aplicar", extra: h("span", { class: "pq-xtra" }, d, nw) });
    if (r === null) return;
    if (later) { setView("report"); return; } /* medido en Desktop: «Not now» cierra el editor y deja la barra «Tiene cambios pendientes en sus consultas» */
    if (discard) { PQ.dirty = false; loadFromModel(true); setView("report"); return; }
    return applyAll(true);
  }
  setView("report");
}
function receiveQueryEdit(query) {
  GDX.dirty.on = true;
  const queries = S.model.queries || [];
  const previous = queries.find((q) => q.name === query.name);
  S.model.queries = previous ? queries.map((q) => q === previous ? query : q) : [...queries, query];
  delete queryColsCache[query.name];
  if (PQ.dirty) {
    const pending = PQ.list.find((q) => q.name === query.name);
    if (pending && pending.m === previous?.m) pending.m = query.m;
  } else {
    loadFromModel();
  }
}
function loadFromModel(force) {
  if (PQ.dirty && !force) return;
  const qs = ((S.model && S.model.queries) || []).map((q) => ({ name: q.name, m: q.m, group: q.group || null, noload: !!q.noload, ...(q.storage ? { storage: q.storage } : {}) }));
  PQ.list = qs;
  PQ.groups = PQ.groups.filter((g) => qs.some((q) => q.group === g));
  if (!PQ.list.some((q) => q.name === PQ.cur)) PQ.cur = PQ.list.length ? PQ.list[0].name : null;
  PQ.sel = 1e9; PQ.selCols = []; PQ.dirty = false;
}

/* ================= selection, context menus, filter dropdown ================= */
function selectCol(name, e) {
  const cols = colNames();
  if (e && e.shiftKey && PQ.anchor && cols.includes(PQ.anchor)) { const a = cols.indexOf(PQ.anchor), b = cols.indexOf(name); PQ.selCols = cols.slice(Math.min(a, b), Math.max(a, b) + 1); }
  else if (e && (e.ctrlKey || e.metaKey)) { PQ.selCols = PQ.selCols.includes(name) ? PQ.selCols.filter((c) => c !== name) : PQ.selCols.concat(name); PQ.anchor = name; }
  else { PQ.selCols = [name]; PQ.anchor = name; }
  paintSel(); updateRibbon(); renderProfile();
}
function paintSel() {
  const cols = colNames();
  document.querySelectorAll("#pq-grid col[data-i]").forEach((c) => c.classList.toggle("sel", PQ.selCols.includes(cols[+c.dataset.i])));
  document.querySelectorAll("#pq-grid th[data-i]").forEach((c) => c.classList.toggle("sel", PQ.selCols.includes(cols[+c.dataset.i])));
}
const typeMenu = c => [...TYM.map(t => t === "-" ? t : {
  l: t[0], typeIcon: DECL[t[1].replace(/^type |\.Type$/g, "")], on: tyExprOf(colNames().indexOf(c)) === t[1], fn: () => A.setType(t[1])
} ), "-", { l: tr("Usar configuración regional..."), fn: A.typeLocale }];
const textMenu = () => [{ l: tr("Formato"), i: "qfmt", sub: opMenu("t", "format") }, { l: tr("Extraer"), i: "qext", sub: opMenu("t", "extract") }];
const dateMenu = (m) => opMenu(m, "date");
function colMenu(c) {
  const i = colNames().indexOf(c), k = tyKey(i), txt = k === "text" || k === "any", num = isNumKey(k), dt = /date/.test(k);
  if (!PQ.selCols.includes(c)) selectCol(c, {});
  return [
    { l: tr("Copiar"), fn: () => navigator.clipboard && navigator.clipboard.writeText(PQ.selCols.join("\n")).catch(() => {}) }, "-",
    { l: tr("Quitar columnas"), i: "qdel", fn: () => A.removeCols() }, { l: tr("Quitar otras columnas"), fn: () => A.keepCols() }, { l: tr("Duplicar columna"), i: "qdup", fn: () => A.dup() }, { l: tr("Quitar duplicados"), fn: () => A.distinct() }, "-",
    { l: tr("Cambiar tipo"), i: "qtype", sub: typeMenu(c) },
    { l: tr("Transformar"), sub: [...(txt ? textMenu() : []), ...(num ? [{ l: tr("Estándar"), sub: opMenu("t", "std") }, { l: tr("Redondeo"), sub: opMenu("t", "round") }, { l: tr("Información"), sub: opMenu("t", "info") }] : []), ...(dt ? [{ l: tr("Fecha"), sub: dateMenu("t") }] : []), ...(!txt && !num && !dt ? [{ l: tr("(sin transformaciones para este tipo)"), dis: true }] : [])] },
    { l: tr("Reemplazar los valores"), i: "qreplace", fn: () => A.replaceVals() }, { l: tr("Reemplazar errores"), fn: () => A.replaceErrors() },
    { l: tr("Rellenar"), i: "qfilld", sub: [{ l: tr("Hacia abajo"), fn: () => A.fill("down") }, { l: tr("Hacia arriba"), fn: () => A.fill("up") }] },
    { l: tr("Dividir columna"), i: "qsplit", sub: [{ l: tr("Por delimitador"), fn: () => A.splitDelim() }, { l: tr("Por número de caracteres"), fn: () => A.splitLen() }] },
    { l: tr("Agrupar por..."), i: "qgroup", fn: () => A.group() }, "-",
    { l: tr("Dinamizar columnas"), i: "qpivot", fn: () => A.pivot() }, { l: tr("Anular dinamización de columnas"), i: "qunpivot", sub: [{ l: tr("Anular dinamización de columnas"), fn: () => A.unpivot() }, { l: tr("Anular dinamización de otras columnas"), fn: () => A.unpivot("other") }] }, "-",
    { l: tr("Mover"), sub: [{ l: tr("Izquierda"), fn: () => A.move("left") }, { l: tr("Derecha"), fn: () => A.move("right") }, { l: tr("Al principio"), fn: () => A.move("start") }, { l: tr("Al final"), fn: () => A.move("end") }] },
    { l: tr("Cambiar nombre..."), fn: () => A.rename(c) },
  ];
}
// último paso de ordenación o filtro que nombra la columna (-1: ninguno)
const colStep = (fn, c) => PQ.steps.map((s) => s.expr.startsWith(fn + "(") && (s.expr.includes(mStr(c)) || s.expr.includes("[" + c + "]") || s.expr.includes("[#" + mStr(c) + "]"))).lastIndexOf(true);
function filterPop(anchor, c, i) {
  const k = tyKey(i), kind = colKind(i), s = colStats(i), isD = /date/.test(k), isN = isNumKey(k) || kind === "int" || kind === "number";
  const ft = isD ? tr("Filtros de fecha") : isN ? tr("Filtros de número") : tr("Filtros de texto");
  const sub = (isD || isN ? [["=", "Es igual a..."], ["<>", tr("No es igual a...")], [">", isD ? "Es posterior a..." : tr("Es mayor que...")], [">=", isD ? "Es posterior o igual a..." : tr("Es mayor o igual que...")], ["<", isD ? "Es anterior a..." : tr("Es menor que...")], ["<=", isD ? "Es anterior o igual a..." : tr("Es menor o igual que...")]]
    : [["=", "Es igual a..."], ["<>", tr("No es igual a...")], ["starts", "Comienza por..."], ["nstarts", "No comienza por..."], ["ends", "Termina con..."], ["nends", "No termina con..."], ["contains", "Contiene..."], ["ncontains", "No contiene..."]]).map(([o, l]) => ({ l, fn: () => A.filterDlg(c, o) }));
  const menu = menuEl([{ l: tr("Orden ascendente"), i: "qsortaz", fn: () => A.sort(true, [c]) }, { l: tr("Orden descendente"), i: "qsortza", fn: () => A.sort(false, [c]) }, { l: tr("Borrar orden"), dis: colStep("Table.Sort", c) < 0, fn: () => deleteStep(colStep("Table.Sort", c)) }, "-", { l: tr("Borrar filtro"), dis: colStep("Table.SelectRows", c) < 0, fn: () => deleteStep(colStep("Table.SelectRows", c)) }, { l: tr("Quitar vacíos"), fn: () => A.removeEmptyOf(c) }, { l: ft, sub }]);
  menu.classList.remove("pq-pop"); menu.classList.add("pq-inline");
  const ents = [...s.cnt.entries()].sort((a, b) => (typeof a[0] === "number" && typeof b[0] === "number" ? a[0] - b[0] : String(a[0]).localeCompare(String(b[0]), "es")));
  const items = ents.map(([v, n]) => ({ v, n, on: true }));
  const nulls = PQ.run.rows.filter((r) => r[i] === null).length;
  if (nulls) items.push({ v: null, n: nulls, on: true });
  const search = h("input", { placeholder: tr("Buscar"), "aria-label": tr("Buscar valores"), class: "pq-fsearch" }), list = h("div", { class: "pq-flist" }), all = h("input", { type: "checkbox", checked: true });
  const draw = () => {
    const q = search.value.trim().toLowerCase();
    list.replaceChildren(h("label", { class: "pq-chk strong" }, all, "(Seleccionar todo)"), ...items.filter((x) => !q || String(x.v === null ? "(null)" : x.v === "" ? "(vacío)" : showCell(x.v, kind)).toLowerCase().includes(q)).map((x) => {
      const cb = h("input", { type: "checkbox", checked: x.on, onchange: () => { x.on = cb.checked; all.checked = items.every((y) => y.on); } });
      return h("label", { class: "pq-chk" }, cb, h("span", { class: "fv" }, x.v === null ? h("i", {}, "(null)") : x.v === "" ? h("i", {}, "(vacío)") : showCell(x.v, kind)), h("span", { class: "fc" }, x.n));
    }));
  };
  all.addEventListener("change", () => { items.forEach((x) => (x.on = all.checked)); draw(); });
  search.addEventListener("input", draw); draw();
  const ok = h("button", { class: "primary", onclick: () => { const inc = items.filter((x) => x.on).map((x) => x.v), exc = items.filter((x) => !x.on).map((x) => x.v); closePop(); if (!exc.length) return; if (!inc.length) { toast(tr("Elige al menos un valor"), true); return; } A.filterValues(c, inc, exc); } }, tr("Aceptar"));
  closePop();
  POP = h("div", { class: "pq-pop pq-filter" }, menu, h("div", { class: "pq-sep" }), search, list, h("div", { class: "pq-fnote" }, PQ.run.total > PQ.run.rows.length ? tr("La lista puede estar incompleta (primeras 1000 filas).") : `${s.distinct} valores distintos`), h("div", { class: "pq-ff" }, ok, h("button", { onclick: closePop }, tr("Cancelar"))));
  const r = anchor.getBoundingClientRect(); popPlace(POP, Math.max(4, r.left - 180), r.bottom + 2);
  search.focus();
}
function stepMenu(i) {
  return [{ l: tr("Editar configuración"), i: "qgear", dis: !hasGear(i), fn: () => stepGear(i) }, { l: tr("Editar fórmula"), fn: () => stepSettings(i) }, { l: tr("Cambiar nombre"), fn: () => startStepRename(i) }, { l: tr("Eliminar"), i: "qdel", fn: () => deleteStep(i) }, { l: tr("Eliminar hasta el final"), fn: () => deleteStep(i, true) }, "-",
    { l: tr("Insertar paso después"), fn: () => insertAfter(i) }, { l: tr("Mover hacia arriba"), dis: i === 0, fn: () => moveStep(i, -1) }, { l: tr("Mover hacia abajo"), dis: i === PQ.steps.length - 1, fn: () => moveStep(i, 1) }];
}
const SCALAR_LIT = /^\s*(-?\d+(?:\.\d+)?|"(?:[^"]|"")*"|true|false)\s*$/;
function toParam(q) {
  const lit = q.m.match(SCALAR_LIT)[1], ty = /^"/.test(lit) ? "Text" : /^(true|false)$/.test(lit) ? "Logical" : /^-?\d+$/.test(lit) ? "Int" : "Number";
  q.m = paramM(/^"/.test(lit) ? lit.slice(1, -1).replace(/""/g, '"') : lit, ty, true); q.noload = true; touch(); if (PQ.cur === q.name) { PQ.sel = 1e9; refresh(); }
}
function moveQuery(q, d) { const k = PQ.list.indexOf(q), j = k + d; if (j < 0 || j >= PQ.list.length) return; PQ.list.splice(k, 1); PQ.list.splice(j, 0, q); PQ.dirty = true; renderQueries(); }
function pasteQuery() { const c = PQ.clip; if (c) return newQuery(c.name + " (2)", c.m, c.group, true); }
function queryMenu(q) {
  return [{ l: tr("Copiar"), fn: () => { PQ.clip = { name: q.name, m: q.m, group: q.group }; navigator.clipboard && navigator.clipboard.writeText(q.m).catch(() => {}); } }, { l: tr("Pegar"), dis: !PQ.clip, fn: pasteQuery }, "-",
    { l: tr("Eliminar"), i: "qx", fn: () => deleteQuery(q) }, { l: tr("Cambiar nombre"), fn: () => startQueryRename(q.name) },
    { l: tr("Habilitar carga"), on: !q.noload && !isParam(q.m), dis: isParam(q.m), fn: () => { q.noload = !q.noload; touch(); } },
    { l: tr("Incluir en la actualización del informe"), on: !q.norefresh && !isParam(q.m), dis: isParam(q.m) || q.noload, fn: () => { q.norefresh = !q.norefresh; touch(); } }, "-",
    { l: tr("Duplicar"), i: "qdup", fn: () => dupQuery(q) }, { l: tr("Referencia"), i: "qmerge", fn: () => refQuery(q) },
    { l: tr("Mover al grupo"), sub: [{ l: tr("Nuevo grupo..."), fn: () => groupQuery(q, "\u0000new") }, { l: tr("Otras consultas (sin grupo)"), fn: () => groupQuery(q, null) }, ...groupNames().map((g) => ({ l: g, raw: true, on: q.group === g, fn: () => groupQuery(q, g) }))] },
    { l: tr("Mover hacia arriba"), dis: PQ.list.indexOf(q) === 0, fn: () => moveQuery(q, -1) }, { l: tr("Mover hacia abajo"), dis: PQ.list.indexOf(q) === PQ.list.length - 1, fn: () => moveQuery(q, 1) }, "-",
    { l: tr("Crear función..."), dis: isParam(q.m), fn: () => createFunction(q) }, { l: tr("Convertir en parámetro"), dis: isParam(q.m) || !SCALAR_LIT.test(q.m), fn: () => toParam(q) }, "-",
    { l: tr("Editor avanzado"), i: "qadv", fn: () => { PQ.cur = q.name; refresh().then(advancedEditor); } }, { l: tr("Propiedades..."), i: "qprops", fn: () => { PQ.cur = q.name; refresh().then(queryProps); } }];
}
function groupMenu(g) {
  return [{ l: tr("Cambiar nombre"), fn: async () => { const v = await form("Cambiar nombre del grupo", [{ id: "n", label: tr("Nombre del grupo"), value: g }], { check: (x) => (x.n.trim() ? "" : "Escribe un nombre") }); if (v) { PQ.list.forEach((q) => { if (q.group === g) q.group = v.n.trim(); }); PQ.groups = PQ.groups.map((x) => (x === g ? v.n.trim() : x)); PQ.dirty = true; renderQueries(); } } },
    { l: tr("Eliminar grupo"), i: "qx", fn: () => { PQ.list.forEach((q) => { if (q.group === g) q.group = null; }); PQ.groups = PQ.groups.filter((x) => x !== g); PQ.dirty = true; renderQueries(); } },
    { l: tr("Nuevo grupo..."), fn: async () => { const v = await form("Nuevo grupo", [{ id: "n", label: tr("Nombre del grupo"), value: "" }], { check: (x) => (x.n.trim() ? "" : "Escribe un nombre") }); if (v) { PQ.groups.push(v.n.trim()); renderQueries(); } } }];
}
function inlineEdit(el, cur, done) {
  const i = inp(cur, { class: "pq-ren", "aria-label": tr("Nuevo nombre") });
  el.replaceChildren(i); i.focus(); i.select();
  let fin = false;
  const end = (ok) => { if (fin) return; fin = true; i.classList.remove("pq-ren"); ok && done(i.value); if (!ok) pqRender(); };
  i.addEventListener("keydown", (e) => { e.stopPropagation(); if (e.key === "Enter") end(true); else if (e.key === "Escape") end(false); });
  i.addEventListener("blur", () => end(true));
  i.addEventListener("click", (e) => e.stopPropagation()); i.addEventListener("dblclick", (e) => e.stopPropagation());
}
function startStepRename(i) { const el = document.querySelectorAll("#pq-steps .pq-step")[i]; if (el) inlineEdit(el.querySelector(".nm"), PQ.steps[i].name, (v) => renameStep(i, v)); }
function startQueryRename(name) { const el = [...document.querySelectorAll("#pq-qlist .pq-item")].find((e) => e.dataset.name === name); if (el) inlineEdit(el.querySelector(".nm"), name, (v) => renameQuery(PQ.list.find((q) => q.name === name), v)); }

/* ================= ribbon ================= */
const on = (k) => () => PQ.opts[k];
const toggle = (k) => () => { PQ.opts[k] = !PQ.opts[k]; layout(); pqRender(); };
// descriptor: {l, i, fn | menu, big, cb (checkbox), need: "col"|"cols"|"tbl"|"q", on: () => bool, tip}
const Bt = (l, i, fn, o = {}) => ({ l, i, fn, ...o });
const mn = (items) => () => items;
const sub = (l, items, o = {}) => ({ l, sub: items, ...o });
const moveMenu = () => [{ l: tr("Izquierda"), fn: () => A.move("left") }, { l: tr("Derecha"), fn: () => A.move("right") }, { l: tr("Al principio"), fn: () => A.move("start") }, { l: tr("Al final"), fn: () => A.move("end") }];
const splitMenu = () => [{ l: tr("Por delimitador"), fn: A.splitDelim }, { l: tr("Por número de caracteres"), fn: A.splitLen }, { l: tr("Por posiciones"), fn: A.splitPos }, "-",
  { l: tr("Por: de minúsculas a mayúsculas"), fn: () => A.splitTrans("lu") }, { l: tr("Por: de mayúsculas a minúsculas"), fn: () => A.splitTrans("ul") }, { l: tr("Por: de dígito a no dígito"), fn: () => A.splitTrans("dn") }, { l: tr("Por: de no dígito a dígito"), fn: () => A.splitTrans("nd") }];
const hdrMenu = () => [{ l: tr("Usar la primera fila como encabezados"), fn: A.promote }, { l: tr("Usar los encabezados como primera fila"), fn: A.demote }];
const typeMenu2 = () => [...TYM.map((t) => (t === "-" ? t : { l: t[0], fn: () => A.setType(t[1]) })), "-", { l: tr("Usar configuración regional..."), fn: A.typeLocale }];
const keepRowsMenu = () => [{ l: tr("Conservar las primeras filas..."), fn: A.keepTop }, { l: tr("Conservar las últimas filas..."), fn: A.keepBottom }, { l: tr("Conservar rango de filas..."), fn: A.keepRange }, "-", { l: tr("Conservar duplicados"), fn: A.keepDups }, { l: tr("Conservar errores"), fn: A.keepErrors }];
const dropRowsMenu = () => [{ l: tr("Quitar las filas superiores..."), fn: A.dropTop }, { l: tr("Quitar las filas inferiores..."), fn: A.dropBottom }, { l: tr("Quitar filas alternas..."), fn: A.alternate }, "-", { l: tr("Quitar duplicados"), fn: A.distinct }, { l: tr("Quitar filas en blanco"), fn: A.dropBlank }, { l: tr("Quitar errores"), fn: A.removeErrors }];
const newSourceMenu = () => [{ hd: "Más comunes" }, { l: tr("Libro de Excel"), i: "excel", big: true, fn: importExcel }, { l: "SQL Server", i: "db", big: true, fn: () => ACT.getdata("Base de datos de SQL Server") }, { l: "Analysis Services", i: "db", big: true, dis: true }, { l: tr("Texto o CSV"), i: "qtable", big: true, fn: CONNECTORS[0].fn },
  { l: "Web", i: "search", big: true, fn: importWeb }, { l: tr("Fuente OData"), i: "qfiles", big: true, fn: importOData }, { l: tr("Consulta en blanco"), i: "newpage", big: true, fn: blankQuery }, "-", { l: tr("Más..."), fn: sourceDlg }];
const closeMenu = () => [{ l: tr("Cerrar y aplicar"), fn: () => applyAll(true) }, { l: tr("Aplicar"), fn: () => applyAll(false) }, { l: tr("Cerrar"), fn: closeEditor }];
const stdGroup = (mode) => [
  G2(mode === "t" ? "Columna de texto" : "De texto", ...(mode === "t" ? [Bt("Dividir\ncolumna", "qsplit", null, { big: true, menu: splitMenu, need: "col" })] : []), Bt("Formato", "qfmt", null, { big: true, menu: mn(opMenu(mode, "format")), need: "col" }),
    [Bt("Combinar columnas", "qdup", A.combineCols, { need: "cols" }), Bt("Extraer", "qext", null, { menu: mn(opMenu(mode, "extract")), need: "col" }), Bt("Analizar", "qadv", null, { menu: mn(opMenu(mode, "parse")), need: "col" })]),
  G2(mode === "t" ? "Columna de número" : "De número", Bt("Estadísticas", "qsum", null, { big: true, menu: mn(statMenu(mode)), need: "col" }), Bt("Estándar", "qnum", null, { big: true, menu: mn(opMenu(mode, "std")), need: "col" }), Bt("Científico", "calc", null, { big: true, menu: mn(opMenu(mode, "sci")), need: "col" }),
    [Bt("Trigonometría", "qtrig", null, { menu: mn(opMenu(mode, "trig")), need: "col" }), Bt("Redondeo", "qround", null, { menu: mn(opMenu(mode, "round")), need: "col" }), Bt("Información", "info", null, { menu: mn(opMenu(mode, "info")), need: "col" })]),
  G2(mode === "t" ? "Columna de fecha y hora" : "De fecha y hora", ...(mode === "t" ? [[Bt("Fecha", "qdate", null, { menu: mn(opMenu(mode, "date")), need: "col" }), Bt("Hora", "recent", null, { menu: mn(opMenu(mode, "time")), need: "col" }), Bt("Duración", "gauge", null, { menu: mn(opMenu(mode, "dur")), need: "col" })]]
    : [Bt("Fecha", "qdate", null, { big: true, menu: mn(opMenu(mode, "date")), need: "col" }), Bt("Hora", "recent", null, { big: true, menu: mn(opMenu(mode, "time")), need: "col" }), Bt("Duración", "gauge", null, { big: true, menu: mn(opMenu(mode, "dur")), need: "col" })]))];
function tabGroups(tab) {
  const typeBtn = (o) => Bt("Tipo de datos: Cualquiera", "qtype", null, { menu: typeMenu2, need: "col", dyn: "type", ...o });
  const consulta = () => G2("Consulta",
    Bt("Actualizar\nvista previa", "refresh", () => refresh(), { big: true, menu: () => [{ l: tr("Actualizar vista previa"), fn: () => refresh() }, { l: tr("Actualizar todo"), fn: () => refreshAll() }, { l: tr("Cancelar actualización"), dis: true, tip: tr("No hay ninguna actualización en curso") }] }),
    [Bt("Propiedades", "qprops", queryProps, { need: "q" }), Bt("Editor avanzado", "qadv", advancedEditor, { need: "q" }),
      Bt("Administrar", "qmanage", null, { menu: () => [{ l: tr("Eliminar"), i: "qx", fn: () => curQ() && deleteQuery(curQ()) }, { l: tr("Duplicar"), i: "qdup", fn: () => curQ() && dupQuery(curQ()) }, { l: tr("Referencia"), i: "qmerge", fn: () => curQ() && refQuery(curQ()) }], need: "q" })]);
  switch (tab) {
    case "Inicio": return [
      G2("Cerrar", Bt("Cerrar y\naplicar", "save", () => applyAll(true), { big: true, menu: closeMenu, split: true })),
      G2("Nueva consulta", Bt("Nuevo\norigen", "qsrc", null, { big: true, menu: newSourceMenu }), Bt("Orígenes\nrecientes", "recent", null, { big: true, menu: recentMenu }), Bt("Especificar\ndatos", "enter", enterData, { big: true })),
      G2("Orígenes de datos", Bt("Configuración de\norigen de datos", "qgear", dataSourceSettings, { big: true })),
      G2("Parámetros", Bt("Administrar\nparámetros", "qparam", null, { big: true, menu: () => [{ l: tr("Administrar parámetros"), fn: () => manageParams(false) }, { l: tr("Editar parámetros"), fn: editParams }, { l: tr("Parámetro nuevo"), fn: () => manageParams(true) }] })),
      G2("Datos de salida", Bt("Exportar los resultados\nde la consulta", "table", exportResults, { big: true, need: "tbl" })),
      consulta(),
      G2("Administrar columnas", Bt("Elegir\ncolumnas", "qchoose", A.chooseCols, { big: true, need: "tbl", menu: () => [{ l: tr("Elegir columnas..."), fn: A.chooseCols }, { l: tr("Ir a columna..."), fn: A.gotoCol }], split: true }), Bt("Quitar\ncolumnas", "qdel", A.removeCols, { big: true, need: "col", menu: () => [{ l: tr("Quitar columnas"), fn: A.removeCols }, { l: tr("Quitar otras columnas"), fn: A.keepCols }], split: true })),
      G2("Reducir filas", Bt("Conservar\nfilas", "qrows", null, { big: true, menu: keepRowsMenu, need: "tbl" }), Bt("Quitar\nfilas", "qdel", null, { big: true, menu: dropRowsMenu, need: "tbl" })),
      G2("Ordenar", [Bt("", "qsortaz", () => A.sort(true), { need: "col", tip: tr("Orden ascendente") }), Bt("", "qsortza", () => A.sort(false), { need: "col", tip: tr("Orden descendente") })]),
      G2("Transformar", Bt("Dividir\ncolumna", "qsplit", null, { big: true, menu: splitMenu, need: "col" }), Bt("Agrupar\npor", "qgroup", A.group, { big: true, need: "tbl" }), [typeBtn(), Bt("Usar la primera fila como encabezados", "qhdr", A.promote, { need: "tbl", menu: hdrMenu, split: true }), Bt("Reemplazar los valores", "qreplace", A.replaceVals, { need: "col" })]),
      G2("Combinar", Bt("Combinar\nconsultas", "qmerge", null, { big: true, need: "tbl", menu: () => [{ l: tr("Combinar consultas"), fn: () => A.merge(false) }, { l: tr("Combinar consultas como nuevas"), fn: () => A.merge(true) }] }), Bt("Anexar\nconsultas", "qappend", null, { big: true, need: "tbl", menu: () => [{ l: tr("Anexar consultas"), fn: () => A.append(false) }, { l: tr("Anexar consultas como nuevas"), fn: () => A.append(true) }] }), Bt("Combinar\narchivos", "qfiles", null, { big: true, dis: true, tip: tr("Combinar archivos (requiere una columna binaria)") }))];
    case "Transformar": return [
      G2("Tabla", Bt("Agrupar\npor", "qgroup", A.group, { big: true, need: "tbl" }), Bt("Usar la primera fila\ncomo encabezados", "qhdr", A.promote, { big: true, need: "tbl", menu: hdrMenu, split: true }), [Bt("Transponer", "qtrans", A.transpose, { need: "tbl" }), Bt("Invertir filas", "qrows", A.reverse, { need: "tbl" }), Bt("Contar filas", "calc", A.countRows, { need: "tbl" })]),
      G2("Cualquier columna", [typeBtn(), Bt("Detectar tipo de datos", "qtype", A.detect, { need: "tbl" }), Bt("Cambiar nombre", "textbox", () => A.rename(), { need: "col" })],
        [Bt("", "qreplace", null, { need: "col", tip: tr("Reemplazar valores"), menu: () => [{ l: tr("Reemplazar los valores"), fn: A.replaceVals }, { l: tr("Reemplazar errores"), fn: A.replaceErrors }] }), Bt("", "qfilld", null, { need: "col", tip: tr("Rellenar"), menu: () => [{ l: tr("Hacia abajo"), fn: () => A.fill("down") }, { l: tr("Hacia arriba"), fn: () => A.fill("up") }] }), Bt("", "qpivot", A.pivot, { need: "col", tip: tr("Dinamizar columna") })],
        [Bt("", "qcols", null, { need: "col", tip: tr("Mover"), menu: moveMenu }), Bt("", "qunpivot", null, { need: "col", tip: tr("Anular dinamización de columnas"), menu: () => [{ l: tr("Anular dinamización de columnas"), fn: () => A.unpivot() }, { l: tr("Anular dinamización de otras columnas"), fn: () => A.unpivot("other") }, { l: tr("Anular dinamización solo de las columnas seleccionadas"), fn: () => A.unpivot() }] }), Bt("", "qlist", A.toList, { need: "col", tip: tr("Convertir en lista") })]),
      ...stdGroup("t"),
      G2("Columna estructurada", Bt("Expandir", "qexpand", A.expand, { big: true, need: "col" }), Bt("Agregar", "qagg", A.aggregate, { big: true, need: "col" }), { cond: "struct" }),
      G2("Scripts", Bt("Ejecutar script\nde R", "qR", () => A.script("R"), { big: true, need: "tbl" }), Bt("Ejecutar script\nde Python", "qPy", () => A.script("Python"), { big: true, need: "tbl" }))];
    case "Agregar columna": return [
      G2("General", Bt("Columna a partir\nde los ejemplos", "qex", () => A.fromExamples(), { big: true, need: "tbl", menu: () => [{ l: tr("A partir de la selección"), fn: () => A.fromExamples() }, { l: tr("De todas las columnas"), fn: () => { PQ.selCols = []; A.fromExamples(); } }] }), Bt("Columna\npersonalizada", "qcustom", A.custom, { big: true, need: "tbl" }), Bt("Invocar función\npersonalizada", "qfunc", A.invoke, { big: true, need: "tbl" }),
        [Bt("Columna condicional", "qcond", A.cond, { need: "tbl" }), Bt("Columna de índice", "qindex", null, { need: "tbl", menu: () => [{ l: tr("Desde 0"), fn: () => A.index(0) }, { l: tr("Desde 1"), fn: () => A.index(1) }, { l: tr("Personalizado..."), fn: A.indexCustom }] }), Bt("Duplicar columna", "qdup", A.dup, { need: "col" })]),
      ...stdGroup("a")];
    case "Vista": return [
      G2("Diseño", Bt("Configuración\nde la consulta", "qprops", toggle("settings"), { big: true, on: on("settings") }), [Bt("Barra de fórmulas", null, toggle("formula"), { cb: true, on: on("formula") })]),
      G2("Vista previa de datos", [Bt("Monoespaciada", null, toggle("mono"), { cb: true, on: on("mono"), need: "tbl" }), Bt("Mostrar espacio en blanco", null, toggle("ws"), { cb: true, on: on("ws"), need: "tbl" }), Bt("Calidad de columnas", null, toggle("quality"), { cb: true, on: on("quality"), need: "tbl" })],
        [Bt("Distribución de columnas", null, toggle("dist"), { cb: true, on: on("dist"), need: "tbl" }), Bt("Perfil de columna", null, toggle("profile"), { cb: true, on: on("profile"), need: "tbl" })]),
      G2("Columnas", Bt("Ir a\ncolumna", "qcols", A.gotoCol, { big: true, need: "tbl" })),
      G2("Uso avanzado", Bt("Editor\navanzado", "qadv", advancedEditor, { big: true, need: "q" })),
      G2("Dependencias", Bt("Dependencias\nde la consulta", "relations", dependencies, { big: true }))];
    case "Herramientas": return [
      G2("Diagnóstico del paso", Bt("Paso del\ndiagnóstico", "qdiag", null, { big: true, need: "tbl", menu: () => [{ l: tr("Diagnosticar paso"), fn: diagnoseStep }] })),
      G2("Diagnósticos de la sesión", Bt("Iniciar\ndiagnósticos", "qdiag", startDiag, { big: true, dyn: "dstart" }), Bt("Detener\ndiagnósticos", "qdiag", stopDiag, { big: true, dyn: "dstop" })),
      G2("Opciones de diagnóstico", Bt("Opciones de\ndiagnóstico", "qgear", diagOptions, { big: true }))];
    case "Ayuda": {
      const url = (u) => () => window.open(u, "_blank", "noopener");
      return [G2("Ayuda", Bt("Aprendizaje\nguiado", "learn", url("https://learn.microsoft.com/training/powerplatform/power-bi"), { big: true }), Bt("Documentación", "book", url("https://learn.microsoft.com/power-query/"), { big: true }), Bt("Vídeos de\naprendizaje", "video", url("https://learn.microsoft.com/training/"), { big: true }),
        Bt("Soporte\ntécnico", "help", url("https://support.fabric.microsoft.com/"), { big: true }), Bt("Acerca\nde", "info", aboutDlg, { big: true })),
      G2("Comunidad", Bt("Blog de\nMicrosoft Fabric", "blog", url("https://powerbi.microsoft.com/blog/"), { big: true }), Bt("Comunidad", "people", url("https://community.fabric.microsoft.com/"), { big: true }), Bt("Guía para\ndesarrolladores", "code", url("https://learn.microsoft.com/power-bi/developer/"), { big: true }),
        Bt("Ejemplos", "samples", url("https://learn.microsoft.com/power-bi/create-reports/sample-datasets"), { big: true }), Bt("Galerías de la\ncomunidad", "panes", url("https://community.fabric.microsoft.com/t5/Data-Stories-Gallery/bd-p/DataStoriesGallery"), { big: true }), Bt("Enviar\nuna idea", "idea", url("https://ideas.fabric.microsoft.com/"), { big: true }))];
    }
    default: return [];
  }
}
const G2 = (name, ...items) => { const last = items[items.length - 1]; const o = last && !Array.isArray(last) && last.cond ? items.pop() : {}; return { name, items, cond: o.cond }; };
function btnEl(b) {
  const lines = tr(b.l || "").split("\n"), nm = (b.l || b.tip || "").replace(/\n/g, " ");
  const label = tr(b.l || b.tip || "").replace(/\n/g, " ");
  const el = h("button", { class: "rbtn " + (b.big ? "big" : "small") + (b.dis ? " dis" : "") + (b.l === "" ? " iconly" : ""), "data-need": b.need || null, "data-dyn": b.dyn || null, "data-l": nm, "aria-label": b.tip ? tr(b.tip) : label, role: b.cb ? "checkbox" : null,
    "aria-pressed": !b.cb && b.on ? String(!!b.on()) : null, "aria-checked": b.cb ? String(!!(b.on && b.on())) : null,
    title: b.tip ? tr(b.tip) : label + (b.dis ? tr(" (aún no disponible en Binam Data)") : ""),
    onclick: (e) => { if (el.classList.contains("dis")) return; if (b.menu && (!b.fn || !b.split)) { popAt(el, b.menu()); } else if (b.fn) b.fn(); } },
  b.cb ? h("span", { class: "cbx" + (b.on && b.on() ? " on" : "") }, ico("chk", 11)) : ico(b.i, b.big ? 32 : 16), b.l === "" ? null : h("span", { class: "lb" }, lines.flatMap((t, k) => (k ? [h("br"), t] : [t])), b.menu ? ico("caret", 9) : null));
  if (b.on && b.on() && !b.cb) el.classList.add("pressed");
  if (b.split && b.menu) el.append(h("span", { class: "sp", title: tr("Más opciones"), onclick: (e) => { e.stopPropagation(); if (!el.classList.contains("dis")) popAt(el, b.menu()); } }));
  if (b.dyn === "type") el.dataset.dyn = "type";
  return el;
}
const PQ_TABS = ["Archivo", "Inicio", "Transformar", "Agregar columna", "Vista", "Herramientas", "Ayuda"];
function renderRibbon() {
  const tabs = $("#pq-tabs"), rib = $("#pq-rib");
  tabs.replaceChildren(...PQ_TABS.map((t) => h("button", { class: "mt" + (t === PQ.tab ? " on" : "") + (t === "Archivo" ? " file" : ""), role: "tab", "data-tab": t, "aria-selected": String(t === PQ.tab), onclick: () => { if (t === "Archivo") { fileMenu(); return; } PQ.tab = t; renderRibbon(); } }, tr(t))));
  rib.replaceChildren(h("div", { class: "rtab on pq-rtab", "data-tab": PQ.tab }, tabGroups(PQ.tab).map((g) => h("div", { class: "rgroup", "data-cond": g.cond || null }, h("div", { class: "rg-items" }, g.items.map((it) => (Array.isArray(it) ? h("div", { class: "rstack" }, it.map(btnEl)) : btnEl(it)))), h("div", { class: "rg-name" }, tr(g.name))))));
  updateRibbon();
}
function updateRibbon() {
  const has = !!(PQ.run && PQ.run.columns.length), nsel = PQ.selCols.length, q = !!curQ();
  document.querySelectorAll("#pq-rib [data-need]").forEach((b) => {
    const n = b.dataset.need;
    b.classList.toggle("dis", !(n === "tbl" ? has : n === "col" ? has && nsel >= 1 : n === "cols" ? has && nsel >= 2 : q));
  });
  const d1 = document.querySelector('#pq-rib [data-dyn="dstart"]'), d2 = document.querySelector('#pq-rib [data-dyn="dstop"]');
  if (d1) d1.classList.toggle("dis", !!PQ.diag);
  if (d2) d2.classList.toggle("dis", !PQ.diag);
  const sk = nsel ? colKind(colNames().indexOf(PQ.selCols[0])) : "";
  document.querySelectorAll('#pq-rib .rgroup[data-cond="struct"]').forEach((g) => { g.hidden = !["table", "record", "list"].includes(sk); });
  const t = document.querySelector('#pq-rib [data-dyn="type"] .lb');
  if (t) { const k = nsel === 1 ? tyKey(colNames().indexOf(PQ.selCols[0])) : null; t.firstChild.textContent = tr("Tipo de datos: {0}", nsel > 1 ? tr("Varios") : k ? tr(TYNAME[k]) : tr("Cualquiera")); }
}

/* ================= Archivo (backstage) menu ================= */
const OPTS_SECTIONS = ["Editor de Binam Queries", "Carga de datos", "Privacidad"];
function fileMenu() {
  closePop();
  document.querySelectorAll(".pq-file").forEach((e) => e.remove());
  const view = $("#view-pq"), right = h("div", { class: "pq-fr" });
  const close = () => { box.remove(); document.removeEventListener("mousedown", outside, true); document.removeEventListener("keydown", esc, true); };
  const outside = (e) => { if (!box.contains(e.target)) close(); }, esc = (e) => { if (e.key === "Escape") close(); };
  const row = (label, icon, o = {}) => {
    const r = h("div", { class: "pq-fi" + (o.dis ? " dis" : ""), role: "menuitem", tabindex: "0", "data-l": label, title: o.dis ? tr("No disponible: usa Archivo ▸ Guardar del informe de Binam Data") : null }, ico(icon, 28), h("span", {}, tr(label)), o.sub ? ico("chevR", 11) : null);
    r.addEventListener("click", () => { if (o.dis) return; if (o.sub) { box.querySelectorAll(".pq-fi.on").forEach((x) => x.classList.remove("on")); r.classList.add("on"); right.replaceChildren(h("div", { class: "pq-frh" }, tr(label)), ...o.sub.map((s) => h("div", { class: "pq-fs", role: "menuitem", tabindex: "0", "data-l": s.l, onclick: () => { close(); s.fn(); } }, ico(s.i, 24), h("span", {}, tr(s.l))))); } else { close(); o.fn(); } });
    r.addEventListener("keydown", (e) => { if (e.key === "Enter") r.click(); });
    return r;
  };
  const box = h("div", { class: "pq-file", role: "menu", "aria-label": tr("Archivo") }, h("div", { class: "pq-ft" }, tr("Archivo")),
    h("div", { class: "pq-fb" }, h("div", { class: "pq-fl" }, row("Cerrar y aplicar", "qcloseapply", { fn: () => applyAll(true) }), row("Aplicar", "qapply", { fn: () => applyAll(false) }), row("Cerrar", "qclose", { fn: closeEditor }), h("div", { class: "pq-sep" }),
      row("Guardar", "save", { fn: async () => { if (await applyAll(true)) ACT.save(); } }), row("Guardar como", "save", { fn: async () => { if (await applyAll(true)) ACT.saveas(); } }), h("div", { class: "pq-sep" }),
      row("Opciones y configuración", "qprops", { sub: [{ l: tr("Opciones"), i: "qprops", fn: optionsDlg }, { l: tr("Configuración de origen de datos"), i: "qgear", fn: dataSourceSettings }] }), h("div", { class: "pq-sep" }),
      row("Ayuda", "info", { sub: [{ l: tr("Documentación"), i: "info", fn: () => window.open("https://learn.microsoft.com/power-query/", "_blank", "noopener") }, { l: tr("Acerca de Binam Data"), i: "info", fn: aboutDlg }] })), right));
  view.append(box);
  setTimeout(() => { document.addEventListener("mousedown", outside, true); document.addEventListener("keydown", esc, true); }, 0);
}
Object.assign(ICON, {
  qcloseapply: '<rect x="4" y="3" width="10" height="16" rx="1"/><path d="M4 8h10"/><path stroke="#c8453c" d="m17 4 4 4M21 4l-4 4"/><path class="a" d="M17 21v-8M14 16l3-3 3 3"/>',
  qapply: '<rect x="4" y="3" width="10" height="16" rx="1"/><path d="M4 8h10"/><path class="a" d="M17 21v-8M14 16l3-3 3 3"/>',
  qclose: '<rect x="4" y="3" width="10" height="16" rx="1"/><path d="M4 8h10"/><path stroke="#c8453c" d="m17 4 4 4M21 4l-4 4"/>',
  qR: '<text x="12" y="19" text-anchor="middle" class="fk" font-size="19" font-weight="700" font-family="Segoe UI,sans-serif">R</text>',
  qPy: '<text x="12" y="18" text-anchor="middle" class="fk" font-size="12" font-weight="700" font-family="Segoe UI,sans-serif">Py</text>',
  qsum: '<text x="12" y="18" text-anchor="middle" class="fk" font-size="15" font-weight="700" font-family="Segoe UI,sans-serif">Σ</text>',
  qtrig: '<path d="M4 19h16M4 19V8l16 11"/><path class="a" d="M10 19a6 6 0 0 0-1.5-4"/>',
  qexpand: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18"/><path class="a" d="M8 14h8M13 11l3 3-3 3"/>',
  qagg: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9h18"/><text x="12" y="18" text-anchor="middle" class="fk" font-size="9" font-weight="700" font-family="Segoe UI,sans-serif">Σ</text>',
  qlist: '<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M9 4v16"/><path class="a" d="M12 9h6M12 13h6M12 17h6"/>',
  qex: '<rect x="3" y="4" width="14" height="16" rx="1"/><path d="M3 9h14M10 4v16"/><path class="b" d="m19 7 .9 2 2.1.2-1.6 1.4.5 2.1-1.9-1.1-1.9 1.1.5-2.1-1.6-1.4 2.1-.2z"/>',
  qdot: '<circle cx="12" cy="12" r="4" class="fk"/>',
});

/* ================= extra Home commands ================= */
const recentSrc = [];
const rememberSrc = (l, fn) => { const k = recentSrc.findIndex((x) => x.l === l); if (k >= 0) recentSrc.splice(k, 1); recentSrc.unshift({ l, fn }); recentSrc.length = Math.min(recentSrc.length, 8); };
const recentMenu = () => (recentSrc.length ? [{ hd: "Orígenes recientes" }, ...recentSrc.map((r) => ({ l: r.l, raw: true, i: "qtable", fn: r.fn }))] : [{ l: tr("No hay orígenes recientes que mostrar."), dis: true, tip: tr("Los orígenes que uses en esta sesión aparecerán aquí") }]);
/* Inicio (Informe/Tabla): runs a connector on the PQ state without opening the editor and loads the result into the model */
window.HOME = {
  recent: () => recentSrc.map((r) => r.l),
  async load(fn) {
    loadFromModel(false); const n0 = PQ.list.length;
    await fn();
    if (PQ.list.length > n0) {
      const nm = PQ.cur, ok = await applyAll(false);
      if (typeof renderAll === "function") renderAll();
      if (!ok) return;
      const notes = loadNotes(S.model), empty = (S.model.emptyQueries || []).includes(nm);
      toast([...(empty ? [] : [tr("Datos cargados: {0}", nm)]), ...notes].join("\n"), notes.length > 0);
    }
  },
  open: (i) => HOME.load(recentSrc[i].fn),
  /* La ficha puede preparar las consultas una vez cargados los nombres del modelo actual. */
  commit(items, edit, label) {
    const mk = async () => {
      const batch = typeof items === "function" ? items() : items;
      const dupe = batch.find((it) => it.group && PQ.list.some((q) => q.name === it.name));
      if (dupe) { toast(tr("Ya existe la consulta «") + dupe.name + tr("» (de una combinación anterior): cámbiale el nombre o elimínala antes."), true); return; }
      for (const it of batch) { await newQuery(it.name, it.m, it.group, it.typed); if (it.noload) { const nq = PQ.list.find((x) => x.name === PQ.cur); if (nq) nq.noload = true; } if (it.detect !== false) await afterLoadDetect(); }
    };
    if (label) rememberSrc(label, mk);
    if (edit) {
      loadFromModel(false);
      return mk().then(() => {
        if (window.START?.visible()) START.done();
        setView("pq");
      });
    }
    return HOME.load(mk);
  },
  folder: (pre) => HOME.load(() => importFolder(pre)), sqlite: (pre) => HOME.load(() => importSqlite(pre)), odbc: (pre) => HOME.load(() => importOdbc(pre)), web: (pre) => HOME.load(() => importWeb(pre)),
  src: (n) => { const c = CONNECTORS.find((x) => x.n === n); return c && !c.dis ? HOME.load(c.fn) : null; },
  settings: () => { loadFromModel(false); return dataSourceSettings(); },
  params: () => { loadFromModel(false); return manageParams(false); },
  hasParams: () => { try { loadFromModel(false); return PQ.list.some((q) => isParam(q.m)); } catch { return false; } },
};
async function refreshAll() { PQ.list.forEach((q) => { delete queryColsCache[q.name]; }); await refresh(); toast(tr("Vista previa actualizada")); }
async function exportResults() {
  if (!needTable()) return;
  let r;
  try { r = await api("POST", "/api/m/run", { m: curQ().m, step: selStepName(), limit: 1e6, queries: others() }); } catch (e) { toast(e.message || String(e), true); return; }
  const cell = (v) => { const s = v === null ? "" : iserr(v) ? "#ERROR" : String(v); return /[",\r\n;]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s; };
  const csv = "﻿" + [r.columns.map(cell).join(","), ...r.rows.map((x) => x.map(cell).join(","))].join("\r\n");
  if (!await PROT.exportar()) return;
  const a = h("a", { href: URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" })), download: (curQ().name || "consulta") + ".csv" });
  document.body.append(a); a.click(); a.remove(); toast(`Exportadas ${r.rows.length} filas a CSV`);
}
async function editParams() {
  const ps = PQ.list.filter((q) => isParam(q.m)).map((q) => ({ q, ...(paramInfo(q.m) || { value: "", type: "Any", required: true }) }));
  if (!ps.length) { toast(tr("No hay parámetros. Crea uno con «Parámetro nuevo»."), true); return; }
  const ins = ps.map((p) => inp(p.value, { "aria-label": p.q.name }));
  const r = await pqDlg(tr("Editar parámetros"), h("div", { class: "pq-form" }, ps.map((p, k) => frow(`${p.q.name} (${(PTYPES.find((t) => t[0] === p.type) || [0, "Cualquiera"])[1]})`, ins[k]))), { onok: () => ps.map((p, k) => paramM(ins[k].value, p.type, p.required)) });
  if (!r || r === true) return;
  ps.forEach((p, k) => { p.q.m = r[k]; });
  PQ.dirty = true; PQ.sel = 1e9; refresh();
}
/* sources used by the queries (literals inside File.Contents, Web.Contents, ...) */
const SRC_RE = /\b(File\.Contents|Folder\.Files|Folder\.Contents|Web\.Contents|Sqlite\.Database|Odbc\.DataSource|Odbc\.Query)\(\s*"((?:[^"]|"")*)"/g;
function listSources() {
  const m = new Map();
  for (const q of PQ.list) {
    let x, any = false;
    SRC_RE.lastIndex = 0;
    while ((x = SRC_RE.exec(q.m))) { any = true; const k = x[1].split(".")[0] + ": " + x[2].replace(/""/g, '"'); (m.get(k) || m.set(k, { kind: x[1], path: x[2].replace(/""/g, '"'), qs: [] }).get(k)).qs.push(q.name); }
    if (!any && /Csv\.Document\(Text\.ToBinary|Json\.Document\("|#table\(/.test(q.m) && !isParam(q.m)) { const k = "Datos incrustados"; (m.get(k) || m.set(k, { kind: "", path: "", qs: [] }).get(k)).qs.push(q.name); }
  }
  return [...m.entries()].map(([k, v]) => ({ label: k, ...v }));
}
async function dataSourceSettings() {
  const src = listSources();
  let pick = src[0] || null;
  const list = h("div", { class: "pq-nav pq-dsl" });
  const draw = () => list.replaceChildren(...(src.length ? src.map((s) => h("label", { class: "pq-chk" }, h("input", { type: "radio", name: "pqds", checked: s === pick, onchange: () => (pick = s) }), h("span", { class: "fv" }, s.label), h("span", { class: "fc" }, s.qs.join(", ")))) : [h("p", { class: "muted" }, tr("Esta sesión no usa orígenes de datos externos."))]));
  draw();
  const change = h("button", { onclick: async () => {
    if (!pick || !pick.path) { toast(tr("Selecciona un origen con ruta o dirección"), true); return; }
    const v = await form(tr("Cambiar origen"), [{ id: "p", label: pick.kind.split(".")[0] === "Web" ? "URL" : tr("Ruta"), value: pick.path }], { check: (x) => (x.p.trim() ? "" : "Escribe un valor") });
    if (!v) return;
    const from = '"' + pick.path.replace(/"/g, '""') + '"', to = mStr(v.p.trim());
    PQ.list.forEach((q) => { if (pick.qs.includes(q.name)) q.m = q.m.split(from).join(to); });
    pick.path = v.p.trim(); pick.label = pick.kind.split(".")[0] + ": " + pick.path; PQ.dirty = true; draw(); refresh();
  } }, tr("Cambiar origen..."));
  await pqDlg(tr("Configuración de origen de datos"), h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, tr("Orígenes de datos de esta sesión")), list, h("div", { class: "pq-row" }, change, h("button", { id: "pqds-clear", title: tr("Olvida el usuario y la contraseña ODBC de esta sesión (Binam Data no los guarda en ningún archivo)"), onclick: async () => { try { await api("DELETE", "/api/odbc/credentials"); toast(tr("Credenciales ODBC olvidadas")); } catch (e) { toast(e.message || String(e), true); } } }, tr("Borrar permisos")))), { ok: tr("Cerrar"), cancel: null, wide: true });
}
async function optionsDlg() {
  const secs = { "Editor de Binam Queries": () => h("div", { class: "pq-form" }, ...[["formula", "Mostrar la barra de fórmulas"], ["settings", "Mostrar el panel de configuración de la consulta"], ["queries", tr("Mostrar el panel de consultas")], ["ws", tr("Mostrar espacio en blanco")], ["mono", "Mostrar valores con fuente monoespaciada"], ["quality", "Mostrar la calidad de las columnas"], ["dist", "Mostrar la distribución de las columnas"]].map(([key, label]) => optionSwitch(label,
    h("input", { type: "checkbox", checked: PQ.opts[key], onchange: (e) => { PQ.opts[key] = e.target.checked; layout(); pqRender(); } })))),
    "Carga de datos": () => h("div", { class: "pq-form" }, h("p", {}, tr("Los perfiles de columna se calculan con las primeras 1000 filas de la vista previa.")), h("p", { class: "muted" }, tr("La carga completa solo se aplica al cerrar y aplicar; Binam Data no admite aún perfiles sobre todo el conjunto de datos."))),
    Privacidad: () => h("div", { class: "pq-form" }, h("p", {}, tr("Binam Data evalúa las consultas en este equipo y no envía datos a servicios externos.")), h("p", { class: "muted" }, tr("Los niveles de privacidad por origen están desactivados."))) };
  let cur = "Editor de Binam Queries";
  const right = h("div", { class: "pq-opr" }), left = h("div", { class: "pq-opl" });
  const draw = () => { left.replaceChildren(...OPTS_SECTIONS.map((s) => h("button", { class: "ghost" + (s === cur ? " on" : ""), onclick: () => { cur = s; draw(); } }, s))); right.replaceChildren(h("h4", {}, cur), secs[cur]()); };
  draw();
  await pqDlg("Opciones", h("div", { class: "pq-op" }, left, right), { wide: true, ok: tr("Aceptar") });
}
function aboutDlg() { return pqDlg("Acerca del Editor de Binam Queries de Binam Data", h("div", { class: "pq-form" }, h("p", {}, tr("Editor de Binam Queries (M) de Binam Data, con motor propio. Cada acción de la cinta añade un paso de M editable en el Editor avanzado.")), h("p", { class: "muted" }, tr("Los nombres de los pasos describen las transformaciones aplicadas."))), { ok: "Cerrar", cancel: null }); }

/* ================= diagnostics (honest, local) ================= */
const stepTimes = async () => {
  const q = curQ(), p = parseLet(q.m);
  if (!p) throw new Error(tr("La consulta no tiene la forma let … in"));
  const out = [], oth = others();
  for (let i = 0; i <= Math.min(PQ.sel, p.steps.length - 1); i++) { const t0 = performance.now(); let n = null, err = ""; try { const r = await api("POST", "/api/m/run", { m: q.m, step: p.steps[i].name, limit: 0, queries: oth }); n = r.total; } catch (e) { err = e.message; } out.push({ s: p.steps[i].name, ms: Math.round(performance.now() - t0), n, err }); }
  return out;
};
const diagTable = (rows) => h("div", { class: "pq-enter" }, h("table", {}, h("thead", {}, h("tr", {}, ["Paso", tr("Duración (ms)"), "Filas"].map((c) => h("th", {}, c)))), h("tbody", {}, rows.map((r) => h("tr", {}, h("td", {}, r.s), h("td", { class: "n" }, String(r.ms)), h("td", { class: "n" }, r.err ? r.err : r.n == null ? "" : String(r.n)))))));
async function diagnoseStep() {
  if (!needTable()) return;
  let rows;
  try { rows = await stepTimes(); } catch (e) { toast(e.message || String(e), true); return; }
  await pqDlg(tr("Diagnóstico del paso"), h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, tr("Tiempo de evaluación de cada paso hasta el seleccionado, medido en este equipo.")), diagTable(rows)), { ok: "Cerrar", cancel: null, wide: true });
}
function startDiag() { PQ.diag = { t0: Date.now(), log: [] }; updateRibbon(); toast(tr("Diagnósticos de la sesión iniciados")); }
async function stopDiag() {
  const d = PQ.diag; if (!d) return;
  PQ.diag = null; updateRibbon();
  await pqDlg(tr("Diagnósticos de la sesión"), h("div", { class: "pq-form" }, h("p", { class: "muted pq-intro" }, `${d.log.length} evaluaciones en ${((Date.now() - d.t0) / 1000).toFixed(1)} s`), diagTable(d.log.map((x) => ({ s: `${x.q} · ${x.s}`, ms: x.ms, n: x.n })))), { ok: "Cerrar", cancel: null, wide: true });
}
async function diagOptions() {
  const c = chk(tr("Registrar cada evaluación de la vista previa"), true); c.box.disabled = true;
  await pqDlg(tr("Opciones de diagnóstico"), h("div", { class: "pq-form" }, c, h("p", { class: "muted" }, tr("Binam Data solo registra la duración de las evaluaciones locales; no hay opciones adicionales."))), { ok: tr("Aceptar") });
}

/* ================= query dependencies / schema ================= */
const queryRefs = (q) => PQ.list.filter((o) => o !== q && mTok(q.m).some((t) => (t.k === "id" || t.k === "qid") && mDecode(q.m.slice(t.s, t.e)) === o.name));
async function dependencies() {
  const nodes = PQ.list.map((q) => ({ q, deps: queryRefs(q).map((o) => o.name) })), depth = {};
  const lvl = (n, seen = []) => { if (depth[n] != null) return depth[n]; if (seen.includes(n)) return 0; const nd = nodes.find((x) => x.q.name === n); return (depth[n] = nd && nd.deps.length ? 1 + Math.max(...nd.deps.map((d) => lvl(d, seen.concat(n)))) : 0); };
  nodes.forEach((n) => lvl(n.q.name));
  const cols = [];
  nodes.forEach((n) => { (cols[depth[n.q.name]] = cols[depth[n.q.name]] || []).push(n); });
  const W = 168, H = 34, GX = 70, GY = 18, pos = {};
  cols.forEach((c, x) => (c || []).forEach((n, y) => (pos[n.q.name] = { x: 16 + x * (W + GX), y: 16 + y * (H + GY) })));
  const wide = 32 + cols.length * (W + GX), tall = 32 + Math.max(1, ...cols.map((c) => (c || []).length)) * (H + GY);
  const s = svg("svg", { class: "pq-dep", width: wide, height: tall, viewBox: `0 0 ${wide} ${tall}`, role: "img", "aria-label": tr("Dependencias de la consulta") });
  nodes.forEach((n) => n.deps.forEach((d) => { const a = pos[d], b = pos[n.q.name]; if (a && b) s.append(svg("path", { d: `M${a.x + W} ${a.y + H / 2} C${a.x + W + GX / 2} ${a.y + H / 2} ${b.x - GX / 2} ${b.y + H / 2} ${b.x} ${b.y + H / 2}`, fill: "none", stroke: "#8a8886", "stroke-width": 1.4, "marker-end": "url(#pqarr)" })); }));
  const defs = svg("defs", {}); defs.innerHTML = '<marker id="pqarr" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0 8 4 0 8z" fill="#8a8886"/></marker>'; s.prepend(defs);
  let schema = null;
  const box = h("div", { class: "pq-depw" });
  const sc = chk(tr("Vista de esquema"), false), st = h("div", { class: "pq-schema", hidden: true });
  nodes.forEach((n) => {
    const p = pos[n.q.name], prm = isParam(n.q.m);
    const g = svg("g", { class: "dn" + (n.q.name === PQ.cur ? " on" : ""), tabindex: "0", role: "button", "data-name": n.q.name, "aria-label": n.q.name });
    g.append(svg("rect", { x: p.x, y: p.y, width: W, height: H, rx: 2 }), svg("text", { x: p.x + 10, y: p.y + 21, "font-style": prm ? "italic" : "normal" }));
    g.lastChild.textContent = (n.q.name.length > 22 ? n.q.name.slice(0, 21) + "…" : n.q.name) + (n.q.noload && !prm ? tr(" (sin carga)") : "");
    g.append(svg("title", {}));
    g.lastChild.textContent = n.q.name + (n.deps.length ? tr("\nDepende de: ") + n.deps.join(", ") : "");
    const go = () => { closeDlgs(); selectQuery(n.q.name); };
    g.addEventListener("dblclick", go); g.addEventListener("keydown", (e) => { if (e.key === "Enter") go(); });
    s.append(g);
  });
  const fill = async () => {
    if (schema) return; schema = true;
    st.replaceChildren(...await Promise.all(PQ.list.filter((q) => !isParam(q.m)).map(async (q) => { let cl; try { cl = await queryCols(q.name); } catch (e) { cl = ["(error: " + e.message + ")"]; } return h("div", { class: "pq-sch" }, h("b", {}, q.name), h("ul", {}, cl.map((c) => h("li", {}, c)))); })));
  };
  sc.box.addEventListener("change", () => { st.hidden = !sc.box.checked; box.hidden = sc.box.checked; if (sc.box.checked) fill(); });
  box.append(s);
  await pqDlg(tr("Dependencias de la consulta"), h("div", { class: "pq-form" }, h("div", { class: "pq-row", style: "margin:0" }, sc, h("small", { class: "muted" }, tr("Doble clic en una consulta para seleccionarla"))), box, st), { wide: true, ok: "Cerrar", cancel: null, cls: "tall" });
}
const closeDlgs = () => document.querySelectorAll(".pq-back").forEach((e) => e.querySelector(".x") && e.querySelector(".x").click());
/* ================= rendering ================= */
const gl = (k) => {
  if (/date|dtz/.test(k)) return ico("cal", 14);
  if (k === "time" || k === "dur") return ico("recent", 14);
  if (k === "tab") return ico("table", 13);
  const t = TYSHORT[k] || "ABC";
  return h("span", { class: "tg" }, ...t.split("\n").flatMap((x, n) => (n ? [h("br"), x] : [x])));
};
function distSvg(i) {
  const d = colDist(i), mx = Math.max(1, ...d.map((x) => x.n)), w = Math.max(d.length, 1);
  const s = svg("svg", { class: "pq-dist", viewBox: `0 0 ${w * 4} 28`, preserveAspectRatio: "none", "aria-hidden": "true" });
  d.forEach((x, k) => s.append(svg("rect", { x: k * 4 + 0.5, y: 28 - Math.max(1, (x.n / mx) * 26), width: 3, height: Math.max(1, (x.n / mx) * 26), class: "b" })));
  return h("div", { class: "pq-distw" }, s, h("div", { class: "pq-dl" }, tr("{0} distintos, {1} únicos", colStats(i).distinct, colStats(i).unique)));
}
function qualityEl(i) {
  const s = colStats(i), n = s.n || 1, row = (cls, l, v) => h("div", { class: "ql" }, h("i", { class: cls }), h("span", {}, l), h("b", {}, pct(v, s.n).replace("%", " %")));
  const seg = (cls, v) => (v ? h("i", { class: cls, style: `width:${(v / n) * 100}%` }) : null);
  return h("div", { class: "pq-q" }, h("div", { class: "bar" }, seg("v", s.valid), seg("e", s.err), seg("n", s.empty)), row("v", tr("Válido"), s.valid), row("e", "Error", s.err), row("n", tr("Vacío"), s.empty));
}
function cellHtml(v, ci, k) {
  if (v === null) return `<td data-i="${ci}"><i class="nul">null</i></td>`;
  if (iserr(v)) return `<td data-i="${ci}" class="er" data-e="${pe(v.error).replace(/"/g, "&quot;")}"><a class="cerr" title="${pe(v.error).replace(/"/g, "&quot;")}">Error</a></td>`;
  if (v === "List" || v === "Record" || v === "Table" || v === "Binary") if (["list", "record", "table", "binary"].includes(k)) return `<td data-i="${ci}"><a class="lnk">${v}</a></td>`;
  let t = showCell(v, k);
  if (PQ.opts.ws && typeof v === "string") t = t.replace(/\r?\n/g, "↵").replace(/\t/g, "→").replace(/^ +| +$/g, (m) => "·".repeat(m.length));
  return `<td data-i="${ci}"${typeof v === "number" ? ' class="n"' : ""}>${pe(t)}</td>`;
}
function renderGrid(host) {
  const run = PQ.run, cols = run.columns;
  const head = h("tr", {}, h("th", { class: "rn" }, ico("qtable", 14)), ...cols.map((c, i) => {
    const k = tyKey(i);
    return h("th", { class: "pq-th", "data-i": i, title: `${c} · ${TYNAME[k]}`, onclick: (e) => selectCol(c, e), oncontextmenu: (e) => { e.preventDefault(); const m = colMenu(c); popMenu(e.clientX, e.clientY, m); } },
      PQ.opts.dist ? distSvg(i) : null,
      h("div", { class: "pq-hd" }, h("button", { class: "ty ty-" + k, title: tr("Tipo: {0}. Clic para cambiar.", tr(TYNAME[k])), "aria-label": tr("Tipo de la columna {0}", c), onclick: (e) => { e.stopPropagation(); if (!PQ.selCols.includes(c)) selectCol(c, {}); popAt(e.currentTarget, typeMenu(c)); } }, gl(k)),
        h("span", { class: "nm", ondblclick: (e) => { e.stopPropagation(); A.rename(c); } }, c),
        ["table","record"].includes(colKind(i)) ? h("button", { class: "fl", title: tr("Expandir"), "aria-label": tr("Expandir ") + c, onclick: e => { e.stopPropagation(); PQ.selCols = [c]; EXTRA.expand(); } }, ico("qexpand", 14)) :
        h("button", { class: "fl", title: tr("Filtrar y ordenar"), "aria-label": tr("Filtrar y ordenar {0}", c), onclick: (e) => { e.stopPropagation(); filterPop(e.currentTarget, c, i); } }, ico("caret", 10))),
      PQ.opts.quality ? qualityEl(i) : null);
  }));
  const tbl = h("table", { id: "pq-grid", class: "pq-grid" + (PQ.opts.mono ? " mono" : "") }, h("colgroup", {}, h("col", { class: "rn" }), cols.map((c, i) => h("col", { "data-i": i }))), h("thead", {}, head), h("tbody"));
  const kinds = cols.map((_, i) => colKind(i));
  let html = "";
  run.rows.forEach((r, ri) => { html += `<tr><td class="rn">${ri + 1}</td>` + r.map((v, ci) => cellHtml(v, ci, kinds[ci])).join("") + "</tr>"; });
  tbl.tBodies[0].innerHTML = html;
  tbl.tBodies[0].addEventListener("mousedown", (e) => { const td = e.target.closest("td[data-i]"); if (td && e.button === 0) { selectCol(cols[+td.dataset.i], e); PQ.cell = { col: cols[+td.dataset.i], row: td.parentElement.sectionRowIndex }; showErr(td.classList.contains("er") ? { col: cols[+td.dataset.i], row: td.parentElement.rowIndex, msg: td.dataset.e } : null); } });
  tbl.tBodies[0].addEventListener("contextmenu", (e) => { const td = e.target.closest("td[data-i]"); if (!td) return; e.preventDefault(); popMenu(e.clientX, e.clientY, colMenu(cols[+td.dataset.i])); });
  host.replaceChildren(h("div", { class: "pq-gridwrap" }, tbl));
  paintSel();
}
function showErr(e) {
  const box = $("#pq-errp");
  if (!box) return;
  PQ.errCell = e; box.hidden = !e;
  if (!e) return;
  const [head, ...more] = String(e.msg).split("\n");
  box.replaceChildren(h("div", { class: "eh" }, ico("qwarn", 14), h("b", {}, "Error"), h("span", { class: "muted" }, ` · columna «${e.col}», fila ${e.row}`), h("span", { class: "grow" }), h("button", { class: "ghost", "aria-label": tr("Cerrar el detalle del error"), onclick: () => showErr(null) }, ico("qx", 11))),
    h("div", { class: "em" }, /^[A-Za-z]+\.Error:/.test(head) ? head : "Expression.Error: " + head), more.join("\n").trim() ? h("pre", {}, more.join("\n").trim()) : null);
}
function renderProfile() {
  const box = $("#pq-prof");
  if (!box) return;
  box.hidden = !(PQ.opts.profile && PQ.run && PQ.run.columns.length);
  if (box.hidden) return;
  const c = PQ.selCols[0] && colNames().includes(PQ.selCols[0]) ? PQ.selCols[0] : colNames()[0], i = colNames().indexOf(c), s = colStats(i), d = colDist(i), mx = Math.max(1, ...d.map((x) => x.n));
  const rows = [["Recuento", s.n], ["Error", s.err], [tr("Vacío"), s.empty], ["Distinto", s.distinct], ["Único", s.unique], ["Mín.", s.min], ["Máx.", s.max]].concat(s.num ? [["Promedio", s.avg], ["Desv. est.", s.sd]] : []);
  box.replaceChildren(h("div", { class: "pq-ps" }, h("h4", {}, tr("Estadísticas de columna")), h("div", { class: "pq-pcol" }, c), h("table", {}, rows.map(([l, v]) => h("tr", {}, h("td", {}, l), h("td", { class: "n" }, v === undefined ? "" : typeof v === "number" ? fmt(v) : showCell(v, colKind(i))))))),
    h("div", { class: "pq-pd" }, h("h4", {}, tr("Distribución de valores")), h("div", { class: "pq-bars" }, d.map((x) => h("div", { class: "pq-bar", title: `${typeof x.label === "number" ? fmt(x.label) : x.label}: ${x.n}` }, h("span", { class: "bl" }, x.label === null || x.label === "" ? "(vacío)" : typeof x.label === "number" ? fmt(x.label) : showCell(x.label, colKind(i))), h("span", { class: "bt" }, h("i", { style: `width:${(x.n / mx) * 100}%` })), h("span", { class: "bn" }, x.n))))));
}
function renderQueries() {
  const box = $("#pq-qlist"), head = $("#pq-qhead");
  if (!box || box.querySelector(".pq-ren")) return; // keep an open inline rename
  head.textContent = tr("Consultas [{0}]", PQ.list.length);
  const item = (q) => {
    const p = isParam(q.m) ? paramInfo(q.m) : null;
    return h("div", { class: "pq-item" + (q.name === PQ.cur ? " on" : "") + (p ? " param" : "") + (q.noload && !p ? " nol" : ""), "data-name": q.name, role: "button", tabindex: "0", title: q.name + (q.noload ? tr(" (carga deshabilitada)") : ""),
      onclick: () => selectQuery(q.name), onkeydown: (e) => { if (e.key === "Enter") selectQuery(q.name); else if (e.key === "F2") startQueryRename(q.name); }, ondblclick: () => startQueryRename(q.name), oncontextmenu: (e) => { e.preventDefault(); popMenu(e.clientX, e.clientY, queryMenu(q)); } },
    ico(p ? "qparam" : /^\s*\([^)]*\)\s*=>/.test(q.m) ? "qfunc" : "qtable", 16), h("span", { class: "nm" }, q.name + (p ? ` (${p.value})` : "")));
  };
  const gs = groupNames(), out = [];
  const sect = (name, qs, isGroup) => {
    const open = !PQ.closedGroups[name];
    out.push(h("div", { class: "pq-grp", oncontextmenu: (e) => { e.preventDefault(); if (isGroup !== false && gs.includes(name)) popMenu(e.clientX, e.clientY, groupMenu(name)); }, onclick: () => { PQ.closedGroups[name] = open; renderQueries(); } }, ico(open ? "caret" : "chevR", 10), ico("qfolder", 14), h("span", {}, isGroup === false ? tr(name) : name), h("small", {}, `[${qs.length}]`)));
    if (open) out.push(...qs.map(item));
  };
  gs.forEach((g) => sect(g, PQ.list.filter((q) => q.group === g)));
  const free = PQ.list.filter((q) => !q.group || !gs.includes(q.group));
  if (gs.length && free.length) sect("Otras consultas", free, false); else out.push(...free.map(item));
  box.replaceChildren(...out);
  if (!PQ.list.length) box.append(h("p", { class: "muted pq-none" }, tr("No hay consultas. Usa «Nuevo origen» para crear una.")));
}
const GEAR = /^(Table\.(SelectRows|Group|SplitColumn|ReplaceValue|ReplaceErrorValues|AddColumn|AddIndexColumn|Pivot|NestedJoin|Combine|FirstN|LastN|Range|Skip|RemoveLastN|AlternateRows|CombineColumns|ExpandTableColumn|ExpandRecordColumn|ExpandListColumn|AggregateTableColumn|SelectColumns)|Csv\.Document|Excel\.Workbook|Json\.Document|Folder\.Files|Web\.Contents|Sqlite\.Database|#table)\b/;
const sourceFields = {
  "Sql.Database": ["Base de datos de SQL Server", ["Servidor (M)", tr("Base de datos (M)")]],
  "OData.Feed": ["OData", [tr("Dirección URL (M)")]],
  "Web.Contents": ["Web", [tr("Dirección URL (M)")]],
};
function sourceCall(expr) {
  const tokens = mTok(expr).filter((t) => t.k !== "ws" && t.k !== "cm");
  const token = (i) => tokens[i] && expr.slice(tokens[i].s, tokens[i].e);
  const outer = token(0);
  const start = ["Csv.Document", "Json.Document", "Text.FromBinary"].includes(outer) && token(2) === "Web.Contents" ? 2 : 0;
  const name = token(start);
  if (!Object.hasOwn(sourceFields, name) || token(start + 1) !== "(") return null;
  const args = [], stack = [];
  let first = start + 2, lets = 0;
  for (let j = first; j < tokens.length; j++) {
    const t = token(j);
    if (tokens[j].k === "id" && t === "let") lets++;
    if (tokens[j].k === "id" && t === "in") lets--;
    if (stack.length === 0 && lets === 0 && (t === "," || t === ")")) {
      if (first === j) return null;
      args.push([tokens[first].s, tokens[j - 1].e]);
      if (t === ")") return args.length >= sourceFields[name][1].length ? { name, args } : null;
      first = j + 1;
    } else if (["(", "[", "{"].includes(t)) {
      stack.push(t);
    } else if ([")", "]", "}"].includes(t)) {
      if (stack.pop() !== { ")": "(", "]": "[", "}": "{" }[t]) return null;
    }
  }
  return null;
}
const hasGear = (i) => {
  const expr = PQ.steps[i].expr;
  return GEAR.test((expr.match(/^\s*[A-Za-z#][\w.]*/) || [""])[0].trim()) || !!sourceCall(expr);
};
async function editSourceStep(i, call) {
  const q = curQ(), step = PQ.steps[i], original = q.m;
  const [title, labels] = sourceFields[call.name];
  const fields = labels.map((label, k) => {
    const [a, b] = call.args[k];
    return { id: String(k), label, value: step.expr.slice(a, b), m: true };
  });
  const v = await form(title, fields, { check: (values) => Object.values(values).every((x) => x.trim()) ? "" : tr("Completa los campos del origen.") });
  if (!v || curQ() !== q || q.m !== original) return;
  let expr = step.expr;
  for (let k = fields.length - 1; k >= 0; k--) {
    const [a, b] = call.args[k];
    expr = expr.slice(0, a) + v[k].trim() + expr.slice(b);
  }
  if (expr !== step.expr) await mutate((p) => { p.steps[i].expr = expr; }, i);
}
async function stepGear(i) {
  const source = sourceCall(PQ.steps[i].expr);
  if (source) return editSourceStep(i, source);
  const m = PQ.steps[i].expr.match(/^(Table\.(?:FirstN|LastN|Skip|RemoveLastN))\((.+),\s*(\d+)\)$/);
  if (!m) return stepSettings(i);
  const t = { FirstN: tr("Conservar las primeras filas"), LastN: tr("Conservar las últimas filas"), Skip: tr("Quitar las filas superiores"), RemoveLastN: tr("Quitar las filas inferiores") }[m[1].slice(6)];
  const v = await askN(t, tr("Número de filas"), +m[3]);
  if (v) await mutate((p) => { p.steps[i].expr = `${m[1]}(${m[2]}, ${v.n})`; }, i);
}
/* «Ejecutar» de un paso no evaluado: pide la confirmación central de scripts y recarga la vista previa y los pasos. */
async function runScripts() {
  if (!(await ScriptConfirm.ensure(true))) return;
  await refresh();
}
function renderSteps() {
  const box = $("#pq-steps");
  if (!box || box.querySelector(".pq-ren")) return; // keep an open inline rename
  const focusedStep = box.contains(document.activeElement) && document.activeElement.closest(".pq-step");
  const q = curQ();
  if (!q || isParam(q.m)) { box.replaceChildren(); return; }
  if (!PQ.steps.length) { box.replaceChildren(h("p", { class: "muted pq-none" }, q.m.trim() ? tr("La consulta no tiene la forma let … in. Edítala en el Editor avanzado.") : tr("Sin pasos."))); return; }
  box.replaceChildren(...PQ.steps.map((s, i) => {
    const st = PQ.status[i], bad = st && st.error, neutral = !bad && st && st.status === "not_evaluated";
    return h("div", { class: "pq-step" + (i === PQ.sel ? " on" : "") + (bad ? " bad" : "") + (neutral ? " neutral" : ""), role: "button", tabindex: "0", title: bad ? st.error : neutral ? st.message || tr("No evaluado") : s.name + "\n\n" + s.expr, "data-i": i,
      onclick: () => { if (PQ.sel !== i) { PQ.sel = i; refresh(); } }, onkeydown: (e) => { if (e.key === "Enter") { PQ.sel = i; refresh(); } else if (e.key === "F2") startStepRename(i); else if (e.key === "Delete") { e.preventDefault(); e.stopPropagation(); deleteStep(i); } },
      ondblclick: (e) => { if (e.target.closest(".gear,.del")) return; startStepRename(i); }, oncontextmenu: (e) => { e.preventDefault(); popMenu(e.clientX, e.clientY, stepMenu(i)); } },
    h("div", { class: "row" }, h("button", { class: "del", title: tr("Eliminar paso"), "aria-label": tr("Eliminar paso {0}", s.name), onclick: (e) => { e.stopPropagation(); deleteStep(i); } }, ico("qx", 10)),
      bad ? h("span", { class: "wi", title: st.error }, ico("qwarn", 13)) : null, neutral ? h("span", { class: "wi-n", "aria-hidden": "true" }, ico("qdot", 10)) : null, h("span", { class: "nm" }, s.name),
      hasGear(i) ? h("button", { class: "gear", title: tr("Editar configuración"), "aria-label": tr("Configuración del paso {0}", s.name), onclick: (e) => { e.stopPropagation(); stepGear(i); } }, ico("qgear", 13)) : null),
    bad ? h("div", { class: "msg" }, st.error) : null,
    neutral ? h("div", { class: "msg pq-neutral", style: "color:var(--muted)" }, st.message || tr("No evaluado"), " ", h("a", { href: "#", class: "pq-run-script", role: "button", onclick: (e) => { e.preventDefault(); e.stopPropagation(); runScripts(); } }, tr("Ejecutar"))) : null);
  }));
  if (focusedStep) box.querySelector(".pq-step.on")?.focus({ preventScroll: true });
}
function renderRight() {
  const q = curQ(), nm = $("#pq-pname");
  if (!nm) return;
  nm.value = q ? q.name : ""; nm.disabled = !q;
}
function renderFormula() {
  const f = $("#pq-formula");
  if (!f) return;
  const q = curQ(), s = PQ.steps[Math.min(PQ.sel, PQ.steps.length - 1)];
  f.value = q ? (PQ.steps.length ? s.expr : q.m) : ""; f.disabled = !q;
  f.dataset.orig = f.value; f.rows = 1; f.style.height = "";
}
function renderFoot() {
  const r = PQ.run, l = $("#pq-foot-l"), rt = $("#pq-foot-r");
  if (!l) return;
  const t = r && r.kind === "table" ? tr("{0} columnas, {1} filas · Generación de perfiles de columna basada en las primeras 1000 filas", r.columns.length, nloc(r.total)) : PQ.err ? tr("Error en la vista previa") : "";
  l.textContent = (t ? t + " · " : "") + tr("PREPARADA");
  rt.textContent = PQ.previewAt ? tr("VISTA PREVIA DESCARGADA A LAS {0}", PQ.previewAt.toLocaleTimeString(I18N.lang, { hour: "2-digit", minute: "2-digit" })) : "";
}
function renderCenter() {
  const host = $("#pq-data"), q = curQ();
  if (!host) return;
  if (!q) {
    host.replaceChildren(h("div", { class: "pq-empty" }, h("p", { class: "big" }, tr("Las consultas están vacías")), h("p", { class: "muted" }, tr("Crea una consulta a partir de un archivo, escribe los datos a mano o empieza con una consulta en blanco.")),
      h("div", { class: "pq-row" }, h("button", { class: "primary", onclick: sourceDlg }, tr("Nuevo origen…")), h("button", { onclick: enterData }, tr("Especificar datos")), h("button", { onclick: blankQuery }, tr("Consulta en blanco")))));
    return;
  }
  if (isParam(q.m)) {
    const p = paramInfo(q.m) || { value: "", type: "Any", required: true };
    const v = inp(p.value, { "aria-label": tr("Valor actual"), onchange: (e) => { try { commit(paramM(e.target.value, p.type, p.required, { desc: p.desc, list: p.list }), 1e9); } catch (er) { toast(er.message, true); e.target.value = p.value; } } });
    host.replaceChildren(h("div", { class: "pq-param" }, h("label", {}, tr("Valor actual")), v, h("div", {}, h("button", { onclick: () => manageParams(false) }, tr("Administrar parámetro")))));
    return;
  }
  if (PQ.err) {
    const raw = String(PQ.err), [head, ...more] = raw.split("\n"), title = /^[A-Za-z]+\.Error:/.test(head) ? head : "Expression.Error: " + head;
    host.replaceChildren(h("div", { class: "pq-error", role: "alert" }, h("div", { class: "hd" }, ico("qwarn", 18), h("span", { class: "tt" }, title)), h("div", { class: "pq-edet" }, h("b", {}, tr("Detalles:")), h("pre", {}, more.join("\n").trim() || PQ.steps.length ? (more.join("\n").trim() || `Paso: ${selStepName() || "(consulta)"}`) : "")),
      h("div", { class: "pq-row" }, PQ.steps.length ? h("button", { onclick: () => stepGear(Math.min(PQ.sel, PQ.steps.length - 1)) }, tr("Editar configuración")) : null, h("button", { onclick: () => advancedEditor() }, tr("Abrir el Editor avanzado")), PQ.steps.length > 1 && PQ.sel > 0 ? h("button", { onclick: () => { PQ.sel = Math.max(0, PQ.sel - 1); refresh(); } }, tr("Ir al paso anterior")) : null)));
    return;
  }
  if (q.storage === "directQuery") { host.replaceChildren(h("div", { class: "pq-scalar pq-dq", id: "pq-dq-note", role: "note" }, h("div", { class: "val" }, tr("DirectQuery: no se importa")), h("div", { class: "muted" }, tr("Los datos de esta tabla se consultan en vivo desde el origen al actualizar un objeto visual. Actualizar no ejecuta esta consulta M.")))); return; }
  if (!PQ.run) { host.replaceChildren(h("p", { class: "muted pq-none" }, tr("Cargando…"))); return; }
  if (PQ.run.kind !== "table" && !PQ.run.columns.length) { host.replaceChildren(h("div", { class: "pq-scalar" }, h("div", { class: "muted" }, PQ.run.kind === "null" ? "null" : PQ.run.kind), h("div", { class: "val" }, PQ.run.shown != null ? PQ.run.shown : ""))); return; }
  renderGrid(host);
}
function pqRender() {
  renderQueries(); renderSteps(); renderRight(); renderFormula(); renderCenter(); renderProfile(); renderFoot(); updateRibbon();
  const w = $("#view-pq"); if (w) w.classList.toggle("pq-busy", false);
}
function layout() {
  const b = $("#pq-body");
  if (!b) return;
  b.classList.toggle("no-left", !PQ.opts.queries); b.classList.toggle("no-right", !PQ.opts.settings);
  $("#pq-fbar").hidden = !PQ.opts.formula;
  renderRibbon();
}

/* ================= mount ================= */
document.addEventListener("DOMContentLoaded", () => {
  const view = $("#view-pq");
  if (!view) return;
  view.append(
    h("div", { class: "pq-head" },
      h("div", { class: "pq-title" }, ico("transform", 16), h("span", { class: "tt" }, tr("Editor de Binam Queries")), h("span", { class: "grow" }), h("button", { class: "ghost", id: "pq-close", title: tr("Cerrar el Editor de Binam Queries"), "aria-label": tr("Cerrar el Editor de Binam Queries"), onclick: closeEditor }, ico("qx", 12))),
      h("div", { class: "pq-tabs", id: "pq-tabs", role: "tablist" }), h("div", { class: "ribbon pq-rib", id: "pq-rib" })),
    h("div", { class: "pq-body", id: "pq-body" },
      h("aside", { class: "pq-left", id: "pq-left", "aria-label": tr("Consultas") },
        h("div", { class: "pq-lh" }, h("span", { class: "pq-h", id: "pq-qhead" }, tr("Consultas")), h("button", { class: "ghost", title: tr("Contraer el panel"), "aria-label": tr("Contraer el panel de consultas"), onclick: toggle("queries") }, ico("dblL", 14))),
        h("div", { class: "pq-qlist", id: "pq-qlist", oncontextmenu: (e) => { if (e.target.id !== "pq-qlist") return; e.preventDefault(); popMenu(e.clientX, e.clientY, [{ l: tr("Pegar"), dis: !PQ.clip, fn: pasteQuery }, { l: tr("Nueva consulta"), sub: newSourceMenu() }, { l: tr("Nuevo grupo..."), fn: groupMenu("")[2].fn }]); } }), h("div", { class: "pq-lf" }, h("button", { class: "ghost link", onclick: sourceDlg }, ico("plus", 12), tr(" Nuevo origen")))),
      h("button", { class: "pq-expand", id: "pq-expand", title: tr("Mostrar el panel de consultas"), "aria-label": tr("Mostrar el panel de consultas"), onclick: toggle("queries") }, ico("chevR", 12)),
      h("section", { class: "pq-center" },
        h("div", { class: "pq-fbar", id: "pq-fbar" },
          h("button", { class: "ghost", title: tr("Descartar"), "aria-label": tr("Descartar los cambios de la fórmula"), onclick: () => renderFormula() }, ico("qx", 12)),
          h("button", { class: "ghost", title: tr("Confirmar"), "aria-label": tr("Confirmar la fórmula"), onclick: () => $("#pq-formula").dispatchEvent(new CustomEvent("commit")) }, ico("qcheck", 14)),
          h("span", { class: "fx" }, "fx"),
          h("textarea", { id: "pq-formula", rows: 1, spellcheck: false, "aria-label": tr("Barra de fórmulas") })),
        h("div", { class: "pq-data", id: "pq-data" }), h("div", { class: "pq-errp", id: "pq-errp", hidden: true }), h("div", { class: "pq-prof", id: "pq-prof", hidden: true }),
        h("div", { class: "pq-foot" }, h("span", { id: "pq-foot-l" }, tr("PREPARADA")), h("span", { class: "grow" }), h("span", { id: "pq-foot-r" }))),
      h("aside", { class: "pq-right", id: "pq-right", "aria-label": tr("Configuración de la consulta") },
        h("div", { class: "pq-lh" }, h("span", { class: "pq-h" }, tr("Configuración de la consulta")), h("button", { class: "ghost", title: tr("Cerrar el panel"), "aria-label": tr("Cerrar el panel de configuración"), onclick: toggle("settings") }, ico("qx", 12))),
        h("div", { class: "pq-sec" }, tr("PROPIEDADES")), h("label", { class: "pq-pn" }, h("span", {}, tr("Nombre")), h("input", { id: "pq-pname", "aria-label": tr("Nombre de la consulta"), onchange: (e) => { const q = curQ(); if (q) { renameQuery(q, e.target.value); if (!e.target.value.trim()) e.target.value = q.name; } } })),
        h("button", { class: "ghost link", onclick: queryProps }, tr("Todas las propiedades")), h("div", { class: "pq-sec" }, tr("PASOS APLICADOS")), h("div", { class: "pq-steps", id: "pq-steps" }))));
  const f = $("#pq-formula");
  const commitF = () => { const q = curQ(); if (!q || f.value === f.dataset.orig) return; if (PQ.steps.length) setStepExpr(Math.min(PQ.sel, PQ.steps.length - 1), f.value); else commit(f.value, 1e9); };
  f.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); commitF(); } else if (e.key === "Escape") { renderFormula(); f.blur(); } });
  f.addEventListener("commit", commitF);
  mSuggest(f);
  f.addEventListener("focus", () => { f.rows = Math.min(8, f.value.split("\n").length + 1); });
  f.addEventListener("blur", () => { f.rows = 1; });
  document.addEventListener("keydown", (e) => {
    if (S.view !== "pq" || e.key !== "Delete" || /INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName) || document.querySelector(".pq-back") || !PQ.selCols.length) return;
    A.removeCols();
  });
  layout();
  document.addEventListener("binam:view", (e) => {
    if (e.detail !== "pq") { closePop(); return; }
    loadFromModel(false);
    renderRibbon();
    refresh();
  });
  window.PQAPI = { cmd(c) { if (c === "apply") return applyAll(true); } };
});
