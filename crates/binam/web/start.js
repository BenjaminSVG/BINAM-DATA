/* Pantalla de INICIO de Binam Data (equivalente a la de Power BI Desktop 2.159): se muestra al arrancar y al cerrar el informe.
   Barra lateral (Inicio, Abrir | Iniciar sesión, Opciones y configuración, Acerca de), aviso descartable propio, seis tarjetas de origen,
   «Recomendado» con la guía propia, y la tabla Recientes / Compartido conmigo. Iconos propios (sin activos de Microsoft).
   Los navegadores automatizados (UI tests, navigator.webdriver) la omiten salvo con ?start=1, igual que el aviso de privacidad. */
(() => {
  const KEY = "binam.recent", KB = "binam.start.banner", MAXR = 20;
  const SVG = (d, n = 48, extra = "") => { const s = document.createElement("span"); s.className = "st-ic"; s.style.fontSize = n + "px"; s.innerHTML = '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"' + extra + ">" + d + "</svg>"; return s; };
  const IC = {
    blank: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/><path d="M12 11v6M9 14h6" stroke="#117865"/>',
    onelake: '<path d="M4 15c0-3 3-4 5-4 1-3 7-3 8 1 2 0 3 1.500 3 3s-1.500 3-3 3H8c-2 0-4-1-4-3z"/>',
    excel: '<rect x="4" y="4" width="16" height="16" rx="1.500"/><path d="M4 9h16M4 14h16M10 4v16" /><path d="M13 11l4 6M17 11l-4 6" stroke="#117865"/>',
    sql: '<ellipse cx="12" cy="6" rx="7" ry="2.500"/><path d="M5 6v12c0 1.400 3 2.500 7 2.500s7-1.100 7-2.500V6M5 12c0 1.400 3 2.500 7 2.500s7-1.100 7-2.500"/>',
    sample: '<rect x="4" y="12" width="3.500" height="8"/><rect x="10.200" y="7" width="3.500" height="13"/><rect x="16.500" y="4" width="3.500" height="16"/>',
    more: '<circle cx="12" cy="12" r="8.500"/><path d="M12 8v8M8 12h8"/>',
    home: '<path d="m4 11 8-7 8 7M6 10v10h12V10"/>', folder: '<path d="M3 7a1 1 0 0 1 1-1h5l2 2h8a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z"/>',
    user: '<circle cx="12" cy="8" r="3.500"/><path d="M5 20c0-4 3-6 7-6s7 2 7 6"/>', gear: '<circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.600 5.600l2.100 2.100M16.300 16.300l2.100 2.100M18.400 5.600l-2.100 2.100M7.700 16.300l-2.100 2.100"/>',
    info: '<circle cx="12" cy="12" r="8.500"/><path d="M12 11v6M12 7.500v.5"/>', mega: '<path d="M4 10v4h3l7 4V6L7 10z"/><path d="M17 9.500a3.500 3.500 0 0 1 0 5"/>',
    x: '<path d="M6 6l12 12M18 6L6 18"/>', chev: '<path d="M6 9l6 6 6-6"/>', left: '<path d="M15 6l-6 6 6 6"/>', right: '<path d="M9 6l6 6-6 6"/>',
    search: '<circle cx="10.500" cy="10.500" r="6"/><path d="M15 15l5 5"/>', filter: '<path d="M4 6h16l-6 7v6l-4-2v-4z"/>', file: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>',
    back: '<path d="M11 6l-6 6 6 6M5 12h14"/>',
  };
  const mk = (k, n = 20) => SVG(IC[k], n);
  const el = (t, a, ...c) => h(t, a || {}, ...c);
  const NATV = () => window.__BINAM_NATIVE__;

  /* ---------- archivos recientes (solo metadatos; el contenido no se guarda) ---------- */
  const load = () => { try { const a = NATV()?.recent ?? JSON.parse(localStorage.getItem(KEY) || "[]"); return Array.isArray(a) ? a.filter((r) => r && typeof r.name === "string") : []; } catch { return []; } };
  const store = (a) => {
    const items = a.slice(0, MAXR);
    if (NATV() && window.ipc) {
      NATV().recent = items;
      window.ipc.postMessage(JSON.stringify({ op: "recent", items }));
    } else try { localStorage.setItem(KEY, JSON.stringify(items)); } catch { /* almacenamiento bloqueado */ }
  };
  const remember = (r) => { const a = load().filter((x) => !(x.name === r.name && x.loc === r.loc)); a.unshift({ kind: "file", loc: "Este equipo", ...r, t: Date.now() }); store(a); if (S0.shown) draw(); };
  const ago = (t) => {
    const s = Math.max(0, (Date.now() - t) / 1000);
    if (s < 60) return tr("hace un momento"); if (s < 3600) { const n = Math.floor(s / 60); return n === 1 ? tr("hace {0} minuto", n) : tr("hace {0} minutos", n); }
    if (s < 86400) { const n = Math.floor(s / 3600); return n === 1 ? tr("hace {0} hora", n) : tr("hace {0} horas", n); } if (s < 2592000) { const n = Math.floor(s / 86400); return n === 1 ? tr("hace {0} día", n) : tr("hace {0} días", n); }
    if (s < 31536000) { const n = Math.floor(s / 2592000); return n === 1 ? tr("hace {0} mes", n) : tr("hace {0} meses", n); }
    const n = Math.floor(s / 31536000); return n === 1 ? tr("hace {0} año", n) : tr("hace {0} años", n);
  };

  /* ---------- estado ---------- */
  const S0 = { shown: false, tab: "Recientes", q: "", types: { project: true, file: true, sample: true }, openSec: { src: true, rec: true }, banner: true, pending: false, rec0: 0 };
  try { S0.banner = localStorage.getItem(KB) !== "0"; } catch { /* ignorar */ }
  let root = null;

  const BLANK = { calc_groups: {}, calcs: [], load: {}, measures: {}, meta: { culture: "es-ES" }, name: tr("Sin título"), openbi: 1, queries: [], relationships: [], report: { pages: [{ id: "p1", name: tr("Página {0}", 1), visuals: [], size: { type: "16:9", w: 1920, h: 1080, va: "mid" }, pbi: { width: 1920, height: 1080 } }] }, tables: {} }; // Desktop 2.160: un informe nuevo y vacío nace en 16:9 de 1920x1080 (notes/41 §C)
  async function blank() {
    try {
      const pgs = (S.report && S.report.pages) || [];
      const vacio = !GDX.dirty.on && !PQ.dirty && !S.model?.tables?.length && !S.model?.queries?.length && pgs.length <= 1 && !pgs.some((p) => p.visuals && p.visuals.length);
      if (!vacio) {
        if (!(await confirmReplace())) { S0.pending = false; return; }
        clearTimeout(saveTimer); S0.pending = true; await api("POST", "/api/project", JSON.stringify(BLANK)); PQ.dirty = false; window.PEND?.sync(); S.page = 0; S.sel = S.cross = null; await loadAll();
      }
      else if (window.PGF) { let ch = false; (S.report.pages || []).forEach((pg) => { if (!pg.size && !(pg.pbi && pg.pbi.width) && !(pg.visuals || []).length) { Object.assign(pg, PGF.newPage()); ch = true; } }); if (ch) { saveReport(); GDX.dirty.on = false; renderCanvas(); } } // ya vacío: las páginas vacías sin tamaño pasan a 1920x1080
      document.querySelector("#savedat").textContent = "";
      done();
    } catch (e) { toast(e.message, true); }
  }
  // oculta la pantalla cuando la acción elegida carga de verdad un informe
  function done() { S0.pending = false; S.opened = true; hide(); }

  const act = (name, arg) => () => { S0.pending = true; const f = ACT[name]; if (f) return f(arg); };
  const GUIDE = () => ACT.notice(tr("Introducción: ¿Qué es Binam Data?"),
    tr("Binam Data es una aplicación de código abierto (MIT) con modelo de datos, Binam Queries (M), DAX e informes con objetos visuales, todo en tu equipo."),
    tr("1. Elige un origen de datos (Libro de Excel, Texto o CSV…) o carga los datos de muestra. 2. Transforma los datos con Binam Queries y define relaciones y medidas DAX en la vista de modelo. 3. Arrastra campos al lienzo para crear objetos visuales y guarda el proyecto (.binam) o expórtalo a PDF, PNG o PowerPoint."),
    tr("Binam Data no usa cuentas, no envía telemetría y funciona sin conexión. La guía completa está en docs/GUIA-USUARIO.md del repositorio."));

  const CARDS = () => [
    { id: "blank", label: tr("Informe en blanco"), ico: "blank", run: blank },
    { id: "onelake", label: tr("Catálogo de OneLake"), ico: "onelake", off: true, tip: tr("No disponible en Binam Data: el catálogo de OneLake es un servicio de Microsoft Fabric en la nube y Binam Data es local, sin cuentas. Usa Libro de Excel o Texto o CSV."), run: () => ACT.onelake && ACT.onelake() },
    { id: "excel", label: tr("Libro de Excel"), ico: "excel", run: act("getdata", "Libro de Excel") },
    { id: "sql", label: "SQL Server", ico: "sql", run: act("getdata", "Base de datos de SQL Server") },
    { id: "sample", label: tr("Empezar con datos de muestra"), ico: "sample", run: act("sample") },
    { id: "more", label: tr("Obtener datos de otros orígenes"), ico: "more", run: act("getdata") },
  ];

  function section(key, title, ...extra) {
    const open = S0.openSec[key];
    return el("div", { class: "st-sec-h" }, el("button", { class: "st-chev" + (open ? " on" : ""), "data-sec": key, "aria-expanded": String(open), "aria-label": title, onclick: () => { S0.openSec[key] = !open; draw(); } }, mk("chev", 14)), el("h2", {}, title), ...extra);
  }

  function table() {
    const q = S0.q.trim().toLowerCase();
    let rows = S0.tab === "Recientes" ? load().filter((r) => S0.types[r.kind] !== false) : [];
    if (q) rows = rows.filter((r) => (r.name + " " + r.loc).toLowerCase().includes(q));
    const empty = S0.tab !== "Recientes" ? tr("Abre un informe de una carpeta compartida (OneDrive, Google Drive, Dropbox o red local).") : load().length ? tr("Ningún archivo coincide con el filtro.") : tr("Aún no hay archivos recientes. Abre un informe o empieza con datos de muestra.");
    return el("div", { class: "st-table", role: "table", "aria-label": tr("Archivos") },
      el("div", { class: "st-tr st-th", role: "row" }, ...["Nombre", "Ubicación", "Abierto"].map((c) => el("div", { role: "columnheader", class: "st-c" + (c === "Nombre" ? " n" : "") }, tr(c)))),
      rows.length ? rows.map((r, i) => el("button", { class: "st-tr st-row", role: "row", "data-i": i, title: r.path || r.name, onclick: () => openRecent(r) },
        el("div", { class: "st-c n", role: "cell" },
          r.kind === "sample" ? mk("sample", 18) : fileIconForName(r.name, 20, r.kind === "project") || mk("file", 18),
          el("span", {}, r.kind === "sample" && r.name === "Ejemplo de Binam Data" ? tr("Ejemplo de Binam Data") : r.name)),
        el("div", { class: "st-c", role: "cell" }, r.loc === "Este equipo" ? tr("Este equipo") : r.loc), el("div", { class: "st-c", role: "cell" }, ago(r.t)))) : [el("p", { class: "st-empty muted", id: "st-empty" }, empty), S0.tab !== "Recientes" ? el("button", { class: "st-bbtn", id: "st-shared-open", onclick: act("abrirCompartido") }, tr("Abrir informe compartido")) : null]);
  }
  async function openRecent(r) {
    S0.pending = true;
    if (r.kind === "sample") return ACT.sample();
    if (NATV() && /\.(?:binam|openbi)$/i.test(r.name) && r.loc && r.loc !== "Este equipo") {
      const path = r.loc + "/" + r.name;
      const file = await NATV().call("recentProject", { path });
      if (file) return window.openFileText(path, file.text);
    }
    if (r.path && window.importPbip) return importPbip(r.path);
    S0.pending = false; toast(tr("Elige de nuevo el archivo «{0}» para abrirlo (Binam Data no guarda copia de tus archivos).", r.name)); ACT.open();
  }

  function filterMenu(btn) {
    document.querySelectorAll(".st-fmenu").forEach((x) => x.remove());
    const r = btn.getBoundingClientRect(), L = [["project", tr("Proyectos de informe")], ["file", tr("Archivos .binam y datos")], ["sample", tr("Datos de muestra")]];
    const m = el("div", { class: "st-fmenu", role: "menu", style: `top:${r.bottom + 4}px;left:${Math.max(8, r.right - 220)}px` },
      ...L.map(([k, t]) => el("label", { role: "menuitemcheckbox", class: "st-fi" }, el("input", { type: "checkbox", "data-k": k, checked: S0.types[k] !== false, onchange: (e) => { S0.types[k] = e.target.checked; draw(); } }), t)));
    document.body.append(m);
    setTimeout(() => document.addEventListener("click", function f(e) { if (m.contains(e.target)) return; m.remove(); document.removeEventListener("click", f); }), 0);
  }

  function side() {
    const it = (id, ic, label, fn, on) => el("button", { class: "st-nav" + (on ? " on" : ""), id: "st-" + id, "aria-current": on ? "page" : null, onclick: fn }, mk(ic, 20), el("span", {}, label));
    return el("nav", { class: "st-side", "aria-label": tr("Inicio") },
      it("n-home", "home", tr("Inicio"), () => {}, true), it("n-open", "folder", tr("Abrir"), act("open")),
      S.opened ? it("n-back", "back", tr("Volver al informe"), () => hide()) : null,
      el("div", { class: "st-sp" }), el("hr", {}),
      it("n-signin", "user", window.sessionLabel?.() || tr("Iniciar sesión"), () => ACT.signin()), it("n-opts", "gear", tr("Opciones y configuración"), () => ACT.options()), it("n-about", "info", tr("Acerca de"), () => ACT.about()));
  }

  function draw() {
    if (!root) return;
    const sc = root.querySelector(".st-main"), top = sc ? sc.scrollTop : 0;
    const banner = S0.banner ? el("div", { class: "st-banner", id: "st-banner", role: "region", "aria-label": tr("Aviso") }, mk("mega", 22),
      el("span", { class: "st-btxt" }, tr("Binam Data es libre y gratuito: tus datos y tus informes se quedan en este equipo, sin cuentas ni telemetría. Consulta la política de privacidad y las licencias.")),
      el("button", { class: "st-bbtn", id: "st-banner-go", onclick: () => ACT.binamInfo() }, tr("Más información")),
      el("button", { class: "st-bx", id: "st-banner-x", "aria-label": tr("Cerrar el aviso"), title: tr("Cerrar"), onclick: () => { S0.banner = false; try { localStorage.setItem(KB, "0"); } catch { /* ignorar */ } draw(); } }, mk("x", 14))) : null;
    const cards = el("div", { class: "st-cards" }, ...CARDS().map((c) => el("button", { class: "st-card" + (c.off ? " off" : ""), id: "st-card-" + c.id, "data-card": c.id, title: c.tip || c.label, "aria-label": c.label, onclick: c.run }, mk(c.ico, 52), el("span", { class: "st-cl" }, c.label))));
    const main = el("div", { class: "st-main" }, banner,
      section("src", tr("Seleccione un origen de datos o empiece con un informe en blanco")), S0.openSec.src ? cards : null,
      section("rec", tr("Recomendado"), el("span", { class: "st-sp" }),
        el("button", { class: "st-arrow", id: "st-rec-prev", "aria-label": tr("Anterior"), onclick: () => { const t = root.querySelector(".st-rec"); t && t.scrollBy({ left: -200, behavior: "smooth" }); } }, mk("left", 14)),
        el("button", { class: "st-arrow", id: "st-rec-next", "aria-label": tr("Siguiente"), onclick: () => { const t = root.querySelector(".st-rec"); t && t.scrollBy({ left: 200, behavior: "smooth" }); } }, mk("right", 14))),
      S0.openSec.rec ? el("div", { class: "st-rec" }, el("button", { class: "st-rcard", id: "st-rec-intro", onclick: GUIA }, el("div", { class: "st-art", "aria-hidden": "true" }, SVG('<rect x="3" y="5" width="18" height="14" rx="1.500"/><path d="M7 15l3-4 3 2 4-5"/><circle cx="8" cy="8.500" r=".8"/>', 44)), el("span", { class: "st-rt" }, tr("Introducción: ¿Qué es Binam Data?")))) : null,
      el("div", { class: "st-tabs", role: "tablist" }, ...["Recientes", "Compartido conmigo"].map((t) => el("button", { class: "st-pill" + (t === S0.tab ? " on" : ""), role: "tab", "aria-selected": String(t === S0.tab), "data-tab": t, onclick: () => { S0.tab = t; draw(); } }, tr(t))),
        el("span", { class: "st-sp" }),
        el("label", { class: "st-search" }, mk("search", 16), el("input", { id: "st-filter", type: "search", placeholder: tr("Filtrar por palabra clave"), "aria-label": tr("Filtrar por palabra clave"), value: S0.q, oninput: (e) => { S0.q = e.target.value; const pos = e.target.selectionStart; draw(); const i = root.querySelector("#st-filter"); i.focus(); i.setSelectionRange(pos, pos); } })),
        el("button", { class: "st-fbtn", id: "st-filter-btn", "aria-haspopup": "menu", onclick: (e) => filterMenu(e.currentTarget) }, mk("filter", 16), tr("Filtro"))),
      table());
    root.replaceChildren(side(), main);
    const nm = root.querySelector(".st-main"); if (nm) nm.scrollTop = top;
  }
  const GUIA = GUIDE;

  function show() {
    if (!root) { root = el("div", { id: "startscreen", class: "startscreen", role: "region", "aria-label": tr("Inicio") }); document.body.append(root); }
    S0.shown = true; root.hidden = false; document.body.classList.add("start-on"); document.querySelectorAll(".st-fmenu").forEach((x) => x.remove()); draw();
  }
  function hide() { S0.shown = false; S0.pending = false; if (root) root.hidden = true; document.body.classList.remove("start-on"); document.querySelectorAll(".st-fmenu").forEach((x) => x.remove()); }

  window.START = { show, hide, done, remember, recent: load, visible: () => S0.shown, clear: () => store([]) };

  document.addEventListener("DOMContentLoaded", () => {
    // un informe se «abre» de verdad cuando la acción elegida termina de cargar datos o un proyecto
    const ra = window.renderAll;
    if (typeof ra === "function") window.renderAll = function (...a) { const r = ra.apply(this, a); if (S0.pending && S0.shown) done(); return r; };
    const of = window.openFileText;
    if (typeof of === "function") window.openFileText = async (name, text) => { const b = S.model; S0.pending = true; await of(name, text); S0.pending = false; if (S.model !== b && !/\.(?:binam|openbi)(?:\.json)?$/i.test(name)) remember({ name, kind: /\.(csv|tsv|txt)$/i.test(name) ? "file" : "project" }); };
    const ip = window.importPbip;
    if (typeof ip === "function") window.importPbip = async (path) => { const b = S.model; S0.pending = true; const ok = await ip(path); S0.pending = false; if (S.model !== b) remember({ name: String(path).split(/[\\/]/).pop() || path, kind: "project", path, loc: String(path).replace(/[\\/][^\\/]*$/, "") || "Este equipo" }); return ok; };
    const sa = ACT.sample;
    if (typeof sa === "function") ACT.sample = async () => { const b = S.model; await sa(); S0.pending = false; if (S.model !== b) { remember({ name: "Ejemplo de Binam Data", kind: "sample", loc: "Binam Data" }); S.opened = true; } };
    // Archivo > Inicio / Cerrar informe devuelven a la pantalla de inicio
    ACT.startscreen = () => show();
    ACT.closereport = async () => {
      if (!(await confirmReplace())) return;
      clearTimeout(saveTimer);
      try {
        await api("POST", "/api/project", JSON.stringify(BLANK)); PQ.dirty = false; window.PEND?.sync(); await loadAll();
        document.querySelector("#savedat").textContent = ""; S.opened = false; show();
      } catch (e) { toast(e.message, true); }
    };
    // abrir un informe (cualquier vía) deja de mostrar Inicio; Esc vuelve al informe si hay uno abierto
    document.addEventListener("keydown", (e) => { if (e.key === "Escape" && S0.shown && S.opened && !document.querySelector(".mdl-modal")) hide(); });
    let auto = false;
    try { auto = !navigator.webdriver || /[?&]start=1\b/.test(location.search); } catch { auto = true; }
    if (/[?&]start=0\b/.test(location.search)) auto = false;
    if (auto && !NATV()?.project && !NATV()?.recuperacion?.id && !NATV()?.recuperacion?.pendientes?.length) { if (NATV() && NATV().privacy === false) { /* el aviso de privacidad va por encima (z-index mayor) */ } show(); }
  });
})();
