"use strict";

/* Interfaz de DirectQuery (docs/DIRECTQUERY.md, T6). Contrato del motor (T5): POST /api/query devuelve dq.{ms,rows,folded,sql_count};
   GET /api/dq/status y POST /api/dq/confirm {origins} (DQ070); POST /api/dq/cancel; GET/PUT /api/dq/settings {dq_cache_ttl_secs};
   POST /api/queries admite storage:"directQuery" y columns. Medido en Desktop 2.160 (notes/49): tarjeta con barra azul continua (DirectQuery)
   o discontinua (Dual), tooltip «Modo de almacenamiento», barra de estado «Mixto» / «DirectQuery (clic para cambiar)», Propiedades > Avanzado
   > «Modo de almacenamiento» (Importar, DirectQuery, Dual) y un aviso al pasar a Importar/Dual. Los textos de los avisos son propios.
   Todo texto del servidor (orígenes, mensajes) se pinta con textContent. Único nombre global: DQ.
   Una tabla DirectQuery de Binam Data es «recuperación en vivo con topes» (1 000 000 de filas, 20 M de celdas, 256 MiB, 30 s), no el motor de Desktop.
   Sin probar con SQL Server real. */
const DQ = (() => {
  const LABEL = { directquery: "DirectQuery", dual: "Dual", import: "Importar" };
  const api0 = window.api;
  const norm = (m) => { const s = String(m || "").toLowerCase(); return s === "directquery" ? "directquery" : s === "dual" ? "dual" : "import"; };
  const entry = (t) => {
    const st = (S.model && S.model.meta && S.model.meta.storage) || {};
    const k = Object.keys(st).find((x) => x.toLowerCase() === String(t).toLowerCase());
    return k ? st[k] : null;
  };
  const modeOf = (t) => {
    const e = entry(t);
    if (e) return norm(e.mode);
    const q = ((S.model && S.model.queries) || []).find((x) => x.name === t);
    return q && String(q.storage || "").toLowerCase() === "directquery" ? "directquery" : "import";
  };
  const tables = () => ((S.model && S.model.tables) || []).map((t) => t.name);
  const hasLive = () => tables().some((t) => modeOf(t) === "directquery");
  const tip = (t) => tr("Modo de almacenamiento: ") + LABEL[modeOf(t)];

  /* resumen de la barra de estado: «Mixto» si hay mezcla de modos, «DirectQuery (clic para cambiar)» si todo es DirectQuery */
  function summary() {
    const ms = new Set(tables().map(modeOf));
    if (!tables().length || (ms.size === 1 && ms.has("import"))) return "";
    if (ms.size > 1) return tr("Modo de almacenamiento: Mixto");
    return tr("Modo de almacenamiento: ") + LABEL[[...ms][0]] + tr(" (clic para cambiar)");
  }
  function syncStatus() {
    const bar = document.querySelector(".statusbar"); if (!bar) return;
    let el = document.getElementById("st-dq");
    if (!el) {
      el = h("button", { id: "st-dq", class: "st-dq", type: "button", title: tr("Cambiar el modo de almacenamiento en la vista de modelo"), onclick: () => { if (typeof setView === "function") setView("model"); } });
      const sp = bar.querySelector(".st-sp"); bar.insertBefore(el, sp);
    }
    const t = summary(); if (el.textContent !== t) el.textContent = t; el.hidden = !t;
  }

  /* resumen de la última consulta en vivo en la barra de estado (6 s) */
  let noteTimer = 0;
  function note(text) {
    const bar = document.querySelector(".statusbar"); if (!bar) return;
    let el = document.getElementById("st-dqnote");
    if (!el) { el = h("span", { id: "st-dqnote", class: "st-dq", role: "status", "aria-live": "polite" }); bar.insertBefore(el, bar.querySelector(".st-sp")); }
    el.textContent = text; el.hidden = !text;
    clearTimeout(noteTimer); noteTimer = setTimeout(() => { el.textContent = ""; el.hidden = true; }, 6000);
  }

  /* ---- vista de modelo: icono, clase y tooltip de la tarjeta ---- */
  const cls = (t) => { const m = modeOf(t); return m === "import" ? "" : " dq-" + m; };
  function badge(t) {
    const m = modeOf(t); if (m === "import") return null;
    const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    s.setAttribute("viewBox", "0 0 16 16"); s.setAttribute("width", "14"); s.setAttribute("height", "14"); s.setAttribute("aria-hidden", "true");
    const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
    p.setAttribute("fill", "none"); p.setAttribute("stroke", "#0f6cbd"); p.setAttribute("stroke-width", "1.4");
    p.setAttribute("d", m === "dual" ? "M2 5h10M9 2l3 3-3 3M14 11H4M7 8l-3 3 3 3" : "M2 2h12v12H2zM5 8h6M8.5 5.5L11 8l-2.5 2.5");
    s.append(p);
    return h("span", { class: "mc-sm dq-ico dq-ico-" + m, title: tip(t), "data-mode": m }, s);
  }

  /* ---- avisos y confirmaciones ---- */
  function modal(id, label, kids, buttons, focusId) {
    return new Promise((resolve) => {
      let done = false;
      const finish = (v) => { if (done) return; done = true; if (d.open) d.close(); d.remove(); resolve(v); };
      const btns = buttons.map((b) => h("button", { type: "button", id: b.id, class: b.primary ? "primary" : "", onclick: () => finish(b.value) }, b.text));
      const d = h("dialog", { id, "aria-label": label }, h("h2", {}, label), ...kids, h("div", { class: "md-f" }, ...btns));
      d.addEventListener("cancel", (e) => { e.preventDefault(); e.stopPropagation(); finish(false); });
      d.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); finish(false); } });
      document.body.append(d); d.showModal();
      const f = d.querySelector("#" + focusId); if (f) f.focus();
    });
  }
  const para = (t, id) => { const p = h("p", id ? { id } : {}); p.textContent = t; return p; };

  /* aviso al cambiar de modo (textos propios; consecuencias medidas en notes/49) */
  function warn(to) {
    const imp = to === "import", name = LABEL[to];
    const kids = [para(tr("Cambiar el modo de almacenamiento a ") + name + tr(" tiene consecuencias. Revísalas antes de continuar."), "dq-w-intro")];
    if (imp) kids.push(para(tr("Este cambio es irreversible: después ya no podrás volver a DirectQuery."), "dq-w-irrev"));
    kids.push(para("La tabla se actualizará al aplicar el cambio; el tiempo depende del volumen de datos.", "dq-w-refresh"));
    return modal("dq-warn", "Modo de almacenamiento", kids, [{ id: "dq-w-ok", text: "Aceptar", primary: true, value: true }, { id: "dq-w-cancel", text: "Cancelar", value: false }], "dq-w-cancel");
  }

  /* DQ070: confirmación de los orígenes que se consultarán en vivo (foco inicial en Cancelar) */
  const asked = new Set();
  function confirmDialog(st) {
    const pend = ((st && st.directquery) || []).filter((x) => x.origin && x.confirmed !== true);
    if (!pend.length) return Promise.resolve(true);
    const origins = [...new Set(pend.map((x) => x.origin))];
    const list = h("ul", { id: "dq-c-list" }); origins.forEach((o) => { const li = h("li", {}); li.textContent = o; list.append(li); });
    const tabs = h("p", { id: "dq-c-tables" }); tabs.textContent = "Tablas: " + pend.map((x) => x.table).join(", ");
    return modal("dq-confirm", "Consulta en vivo (DirectQuery)", [
      para(tr("Este proyecto consulta en vivo estos orígenes cada vez que se actualiza un objeto visual. Binam Data no los consulta hasta que lo confirmes. Solo se envían consultas SELECT y siguen aplicándose la política de red y las credenciales guardadas."), "dq-c-text"), list, tabs],
    [{ id: "dq-c-ok", text: "Permitir consultas en vivo", primary: true, value: true }, { id: "dq-c-cancel", text: "Cancelar", value: false }], "dq-c-cancel").then(async (ok) => {
      if (!ok) return false;
      try { await api0("POST", "/api/dq/confirm", { origins }); origins.forEach((o) => asked.delete(o)); return true; } catch (e) { if (typeof toast === "function") toast(e.message, true); return false; }
    });
  }
  /* pregunta una sola vez por conjunto de orígenes pendientes (tras cancelar solo vuelve a preguntar un error DQ070 explícito) */
  async function check(st, explicit) {
    const pend = ((st && st.directquery) || []).filter((x) => x.origin && x.confirmed !== true).map((x) => x.origin);
    if (!pend.length || document.getElementById("dq-confirm")) return false;
    const key = pend.sort().join("|");
    if (!explicit && asked.has(key)) return false;
    asked.add(key);
    return confirmDialog(st);
  }

  /* ---- errores legibles: «mensaje (DQxxx)» ---- */
  const CODE = /^(DQ\d{3}|DQ\.Cancelled)\s+([\s\S]*)$/;
  function decorate(e) {
    if (!e || typeof e.message !== "string" || e.dqCode) return e;
    const m = CODE.exec(e.message), byCode = typeof e.code === "string" && /^DQ(\d{3}|\.Cancelled)$/.test(e.code) ? e.code : null;
    if (!m && !byCode) return e;
    e.dqCode = m ? m[1] : byCode; e.dqText = (m ? m[2] : e.message).trim();
    e.message = e.dqText + " (" + e.dqCode + ")";
    return e;
  }

  /* ---- indicador de consulta en vivo con Cancelar ---- */
  let live = 0, liveTimer = 0;
  function liveEl() {
    let el = document.getElementById("dq-live");
    if (!el) {
      const txt = h("span", { id: "dq-live-t" }, tr("Consultando el origen DirectQuery en vivo…"));
      const btn = h("button", { id: "dq-cancel", type: "button", onclick: async () => { btn.disabled = true; try { await api0("POST", "/api/dq/cancel"); } catch (e) { /* ya terminó */ } } }, "Cancelar");
      el = h("div", { id: "dq-live", class: "dq-live", role: "status", "aria-live": "polite", hidden: true }, txt, btn);
      document.body.append(el);
    }
    return el;
  }
  function liveBegin() {
    live++;
    clearTimeout(liveTimer);
    liveTimer = setTimeout(() => { if (live > 0) { const el = liveEl(); el.hidden = false; const b = el.querySelector("#dq-cancel"); if (b) b.disabled = false; } }, 150);
  }
  function liveEnd() {
    live = Math.max(0, live - 1);
    if (!live) { clearTimeout(liveTimer); const el = document.getElementById("dq-live"); if (el) el.hidden = true; }
  }

  /* envoltorio central de window.api */
  const isVisualQuery = (method, url) => method === "POST" && /^\/api\/query(\?|$)/.test(String(url));
  window.api = async function (method, url, body) {
    const q = isVisualQuery(method, url) && hasLive();
    if (q) liveBegin();
    let retried = false;
    try {
      for (;;) {
        try {
          const r = await api0.call(this, method, url, body);
          if (r && typeof r === "object") {
            if (r.dq && r.dq.status === "pending_confirmation") setTimeout(() => check(r.dq, false), 0);
            else if (q && r.dq && typeof r.dq.sql_count === "number") note("DirectQuery: " + r.dq.ms + " ms, " + r.dq.rows + " filas, " + r.dq.sql_count + (r.dq.sql_count === 1 ? " consulta SQL" : " consultas SQL"));
            if (r.tables && r.meta) setTimeout(syncStatus, 0);
          }
          return r;
        } catch (e) {
          if (q && !retried && e && (e.code === "DQ070" || /^DQ070\b/.test(String(e.message)))) {
            retried = true;
            let st = null; try { st = await api0("GET", "/api/dq/status"); } catch { /* sin estado: se propaga el error original */ }
            if (st && (await check(st, true))) continue;
          }
          throw decorate(e);
        }
      }
    } finally { if (q) liveEnd(); }
  };

  /* ---- cambio de modo de almacenamiento (Propiedades > Avanzado) ---- */
  async function setMode(t, to) {
    const from = modeOf(t); if (to === from) return false;
    if (to !== "directquery" && !(await warn(to))) return false;
    const q = ((S.model && S.model.queries) || []).find((x) => x.name === t);
    try {
      if (to === "directquery") {
        if (!q) throw new Error(tr("La tabla no tiene una consulta M de origen."));
        S.model = await window.api("POST", "/api/queries", { name: t, m: q.m, storage: "directQuery" });
      } else {
        const meta = JSON.parse(JSON.stringify((S.model && S.model.meta) || {}));
        meta.storage = meta.storage || {};
        const k = Object.keys(meta.storage).find((x) => x.toLowerCase() === t.toLowerCase());
        if (to === "dual") meta.storage[k || t] = { ...(meta.storage[k] || {}), mode: "dual" }; else if (k) delete meta.storage[k];
        S.model = await window.api("PUT", "/api/meta", meta);
        if (q) S.model = await window.api("POST", "/api/queries", { name: t, m: q.m, load: true });
      }
      if (typeof renderAll === "function") renderAll();
      syncStatus();
      if (typeof toast === "function") toast(tr("Modo de almacenamiento de «") + t + tr("»: ") + LABEL[to]);
      return true;
    } catch (e) {
      if (typeof renderAll === "function") renderAll();
      if (typeof toast === "function") toast(tr("No se pudo cambiar el modo de almacenamiento: ") + e.message, true);
      return false;
    }
  }
  /* lista desplegable de Propiedades; Importar -> DirectQuery no existe (irreversible), por eso se desactiva en tablas Importar */
  function select(t) {
    const cur = modeOf(t);
    const sel = h("select", { id: "pr-storage", "aria-label": tr("Modo de almacenamiento"), onchange: async (e) => { const to = e.target.value; const ok = await setMode(t, to); if (!ok) e.target.value = modeOf(t); } },
      ["import", "directquery", "dual"].map((m) => h("option", { value: m, selected: m === cur, disabled: m === "directquery" && cur === "import", title: m === "directquery" && cur === "import" ? tr("Una tabla Importar no puede pasar a DirectQuery") : null }, LABEL[m])));
    return sel;
  }

  /* ---- Obtener datos: crea las tablas DirectQuery sin traer filas ---- */
  async function create(items, edit) {
    const made = [];
    for (const it of items) {
      const probe = await window.api("POST", "/api/m/run", { m: it.m, limit: 1 });
      const cols = (probe.columns || []).map((c) => (typeof c === "string" ? c : c.name));
      S.model = await window.api("POST", "/api/queries", { name: it.name, m: it.m, storage: "directQuery", columns: cols });
      made.push(it.name);
    }
    if (typeof renderAll === "function") renderAll();
    syncStatus();
    if (typeof toast === "function") toast(tr("Tablas DirectQuery creadas: ") + made.join(", "));
    if (edit && typeof loadFromModel === "function" && typeof setView === "function") { loadFromModel(true); setView("pq"); }
    return made;
  }

  /* ---- Opciones > DirectQuery ---- */
  async function drawOptions() {
    const pane = document.querySelector(".opbox .op-r");
    if (!pane || !document.querySelector(".opbox .op-c.on[data-c='DirectQuery']") || pane.querySelector("#dq-options")) return;
    const sec = h("div", { id: "dq-options", class: "dq-options" });
    pane.append(sec);
    const msg = h("p", { id: "dq-opt-msg", class: "muted" });
    const ttl = h("input", { id: "dq-ttl", type: "number", min: "0", max: "300", step: "1", value: "0", "aria-label": tr("Duración de la caché en segundos") });
    const box = pane.closest(".mdl-modal"); // box.dqTtl: valor escrito y aún sin guardar (sobrevive al cambiar de categoría)
    const limits = h("ul", { id: "dq-limits" });
    const origins = h("ul", { id: "dq-origins" });
    const invalid = tr("La caché debe estar entre 0 y 300 segundos.");
    const valid = (v) => v !== "" && Number(v) >= 0 && Number(v) <= 300;
    ttl.addEventListener("input", () => {
      const v = (box.dqTtl = ttl.value);
      msg.textContent = valid(v) ? tr("Se guardará al pulsar Aceptar.") : invalid; msg.className = valid(v) ? "muted" : "md-err";
      box.pending.set("dqTtl", async () => {
        if (!valid(v)) throw new Error(invalid);
        await api0("PUT", "/api/dq/settings", { dq_cache_ttl_secs: Math.floor(Number(v)) });
      });
    });
    sec.append(h("h3", { style: "margin:14px 0 2px" }, "Consultas en vivo"),
      h("label", { class: "op-row" }, tr("Duración de la caché de resultados (s, 0–300; 0 = sin caché)"), ttl), msg,
      h("h3", { style: "margin:14px 0 2px" }, tr("Límites por consulta (solo lectura)")), limits,
      h("h3", { style: "margin:14px 0 2px" }, tr("Orígenes del proyecto")), origins,
      h("p", { class: "muted" }, tr("Una tabla DirectQuery de Binam Data recupera datos en vivo con estos topes; no es el motor de Desktop. Sin probar con SQL Server real.")));
    const li = (t) => { const e = h("li", {}); e.textContent = t; return e; };
    try {
      const s = await api0("GET", "/api/dq/settings"), st = await api0("GET", "/api/dq/status");
      ttl.value = box.dqTtl ?? String(s.dq_cache_ttl_secs || 0);
      const L = s.limits || {}, f = (n) => nloc(Number(n));
      limits.replaceChildren(li("Filas: " + f(L.rows)), li("Celdas: " + f(L.cells)), li(tr("Tamaño: ") + f(Math.round(L.bytes / 1048576)) + " MiB"), li("Columnas: " + f(L.columns)), li(tr("Tiempo máximo: ") + f(L.timeout_secs) + " s"));
      const dqs = st.directquery || [];
      origins.replaceChildren(...(dqs.length ? dqs.map((x) => li(x.table + " → " + (x.origin || tr("origen no reconocido")) + (x.origin ? (x.confirmed ? " (confirmado)" : tr(" (pendiente de confirmar)")) : ""))) : [li(tr("El proyecto no tiene tablas DirectQuery."))]));
      if (dqs.some((x) => x.origin && !x.confirmed)) {
        const b = h("button", { id: "dq-opt-confirm", type: "button", onclick: async () => { await check(st, true); document.getElementById("dq-options")?.remove(); drawOptions(); } }, tr("Confirmar orígenes…"));
        sec.append(b);
      }
    } catch (e) { msg.textContent = tr("No se pudo leer la configuración de DirectQuery: ") + e.message; msg.className = "md-err"; }
  }
  new MutationObserver(() => { drawOptions(); }).observe(document.body, { childList: true, subtree: true });

  setInterval(syncStatus, 800);
  document.addEventListener("DOMContentLoaded", syncStatus);
  syncStatus();
  /* callback `done` del navegador de tablas de Obtener datos para el modo DirectQuery */
  const done = (m) => async (items, edit) => {
    if (!items.length) return;
    m.remove();
    try { await create(items, edit); } catch (e) { if (typeof toast === "function") toast(tr("No se pudo crear la tabla DirectQuery: ") + e.message, true); }
  };
  return { done, modeOf, label: (t) => LABEL[modeOf(t)], tip, cls, badge, select, setMode, summary, check, create, hasLive, decorate, warn };
})();

window.DQ = DQ; // model.js lo consulta como window.DQ (una const global no es propiedad de window)
