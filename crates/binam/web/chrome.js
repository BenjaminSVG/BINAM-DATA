"use strict";
/* Binam Data chrome: contextual ribbon tabs, dialogs (Obtener datos, Opciones, Acerca de, Guardar como, Publicar, Temas, Introducir datos),
   honest "no disponible" dialogs, TMDL view and persisted options. Loaded last; everything runs at click time. */

(() => {
/* ---------- modal helper (same look as the model dialogs) ---------- */
function dlg(title, body, foot, cls = "") {
  document.querySelectorAll(".mdl-modal").forEach((x) => x.remove());
  const m = h("div", { class: "mdl-modal", role: "dialog", "aria-modal": "true", "aria-label": title },
    h("div", { class: "md-box " + cls }, h("div", { class: "md-h" }, h("b", {}, title), h("button", { class: "md-x", "aria-label": "Cerrar", onclick: () => m.remove() }, ico("xmark", 14))),
      h("div", { class: "md-b" }, body), h("div", { class: "md-f" }, foot)));
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") m.remove(); });
  document.body.append(m);
  (m.querySelector("input,textarea,select,button.primary") || m.querySelector(".md-x")).focus();
  return m;
}
const closeBtn = (m, t = "Cerrar") => h("button", { class: "primary", onclick: () => m.remove() }, t);
ACT.notice = (title, ...paras) => info(title, ...paras.filter(Boolean));
ACT.dlg = (...a) => dlg(...a);
function info(title, ...paras) { const m = dlg(title, paras.map((p) => h("p", {}, p)), []); m.querySelector(".md-f").append(h("span", { class: "sp" }), closeBtn(m, "Aceptar")); return m; }

/* ---------- persisted options ---------- */
const OPT_DEF = { grid: false, statusbar: true, ribbonMin: false, ribbonCompact: false, csvSep: ",", theme: 0,
  // Opciones > Editor de Power Query (Desktop 2.160, notes/46 §1): cuatro marcadas, dos desmarcadas
  pqQueryPanel: true, pqFormulaBar: true, pqMonoPreview: false, pqWhitespace: true, pqIntellisense: true };
const OPT = (() => { let o = {}; try { o = JSON.parse(localStorage.getItem("binam.options") || "{}"); } catch { /* storage blocked */ } return { ...OPT_DEF, ...o }; })();
window.OPT = OPT;
function saveOpt(o = OPT) { try { localStorage.setItem("binam.options", JSON.stringify(o)); return true; } catch { return false; } }
window.saveOpt = saveOpt; window.applyOpt = (...a) => applyOpt(...a);
function applyOpt() {
  $(".statusbar").hidden = !OPT.statusbar;
  $("#ribbon").classList.toggle("min", !!OPT.ribbonMin);
  if (typeof MST !== "undefined" && MST.ctx && $("#ribbon").classList.contains("compact") !== !!OPT.ribbonCompact) mountMenu(MST.ctx, $("#menutabs"), $("#ribbon"), MST);
  // Editor de Power Query: las casillas de Opciones escriben en PQ.opts (pq.js) y se aplican al instante
  try {
    if (typeof PQ !== "undefined" && PQ.opts) {
      PQ.opts.settings = !!OPT.pqQueryPanel; PQ.opts.formula = !!OPT.pqFormulaBar; PQ.opts.mono = !!OPT.pqMonoPreview;
      PQ.opts.ws = !!OPT.pqWhitespace; PQ.opts.intellisense = OPT.pqIntellisense !== false;
      if (typeof layout === "function") layout();
      if (typeof pqRender === "function") pqRender();
    }
  } catch { /* el editor de Power Query aún no está montado */ }
}

/* ---------- honest dialogs for what Binam Data cannot do ---------- */
const CLOUD = /publicar|onelake|dataverse|confidencialidad|copilot|power\s*apps|power\s*automate|preparaci[oó]n de datos|compartir|comunidad|sql server|paginado|preguntas y respuestas|esquema ling|lenguaje|servicios de/i;
ACT.na = (label) => {
  const l = String(label || "").replace(/\s+/g, " ");
  if (/^or[ií]genes recientes$/i.test(l)) return ddMenu("recent");
  if (/^m[aá]s objetos visuales$/i.test(l)) return ddMenu("morevisuals");
  info(l, /copilot|preparaci[oó]n/i.test(l) ? "Esta función usa servicios de IA en la nube de Microsoft. Binam Data es local, no usa cuentas ni envía datos, así que no está disponible." :
    CLOUD.test(l) ? CLOUD_MSG :
      "«" + l + "» es una función local que Binam Data aún no ha implementado.");
};
ACT.signin = () => info("Iniciar sesión", "Binam Data no usa cuentas: no hay inicio de sesión, ni telemetría, ni servicios en la nube.", "Tus datos se guardan solo en este equipo.");

/* ---------- Acerca de ---------- */
ACT.about = () => {
  const opener = document.activeElement;
  const currentVersion = $('meta[name="binam-version"]')?.content;
  const version = h("b", {}, currentVersion ? "Binam Data Analysis " + currentVersion : "Binam Data Analysis");
  const m = dlg("Acerca de Binam Data Analysis", [h("p", {}, version), h("p", {}, "Aplicación de escritorio de código abierto (MIT), con motor DAX y Binam Queries (M) propios."), h("p", { class: "muted" }, "Sin telemetría. Power BI es una marca de Microsoft; Binam Data no está afiliado.")], []);
  fetch("/legal/build").then((response) => {
    if (!response.ok) throw new Error("Información de compilación no disponible");
    return response.json();
  }).then(({ version: number, build }) => {
    version.textContent = "Binam Data Analysis " + number + (build ? " · Compilación " + build : "");
  }).catch(() => {});
  const accept = closeBtn(m, "Aceptar");
  const restoreFocus = () => { if (opener?.isConnected) opener.focus(); };
  accept.addEventListener("click", restoreFocus);
  m.querySelector(".md-x").addEventListener("click", restoreFocus);
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") restoreFocus(); });
  m.querySelector(".md-f").append(h("button", { onclick: ACT.legal }, "Licencias y aviso legal"), h("button", { onclick: ACT.privacy }, "Privacidad"), h("span", { class: "sp" }), accept);
  accept.focus();
};

// El checkbox nativo conserva checked, change y Espacio. El rol expone su estado como interruptor.
window.optionSwitch = (label, input) => {
  input.setAttribute("role", "switch");
  input.setAttribute("aria-label", label);
  input.classList.add("op-switch-input");
  return h("label", { class: "op-row op-switch" }, h("span", {}, label),
    h("span", { class: "op-switch-control" }, input,
      h("span", { class: "op-switch-state", "aria-hidden": "true" },
        h("span", { class: "off" }, "Desactivado"), h("span", { class: "on" }, "Activado"))));
};

/* ---------- Guardar como ---------- */
ACT.saveas = () => {
  if (NAT() && window.PBFILE) return PBFILE.saveAsNative(); // Desktop: cuadro nativo con los tipos .pbix / .pbit / .pbip / .binam
  const name = h("input", { id: "sa-name", value: (S.report?.title || $("#projname").value || "Informe").replace(/[^\w\- áéíóúñÁÉÍÓÚÑ]/g, ""), style: "width:100%" });
  const m = dlg("Guardar como", [h("p", {}, "El proyecto se guarda en un archivo .binam (modelo, consultas M e informe)."), h("label", {}, "Nombre de archivo"), name], []);
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "sa-ok", onclick: async () => {
    try {
      const j = await api("GET", "/api/project"), n = name.value.trim() || "proyecto";
      S.report.title = n; $("#projname").value = n; saveReport();
      await saveFile(n + ".binam", "application/json", JSON.stringify(j)); m.remove();
    } catch (e) { toast(e.message, true); }
  } }, "Guardar"), h("button", { id: "sa-pbip", title: "Modelo TMDL e informe PBIR en una carpeta nueva", onclick: async () => {
    m.style.display = "none"; // the path dialog (z-index 80) would open behind this modal (z-index 1000) and could not be clicked
    const r = await askPath("Guardar como PBIP", "Carpeta de destino", "C:\\proyectos\\Ventas", () => ({ el: h("small", { class: "muted" }, "Se crean .pbip, .SemanticModel y .Report; no se sobrescribe nada existente. Los datos no se exportan."), get: () => null }));
    m.style.display = "";
    if (!r || !r.path) return;
    try {
      await saveReport();
      const x = await api("POST", "/api/export_pbip", { dir: r.path });
      const w = (x.diagnostics || []).filter((d) => d.severity === "warning").length;
      m.remove(); toast(w ? `PBIP guardado (${w} aviso(s)): ${x.pbip}` : `PBIP guardado: ${x.pbip}`, !!w);
    } catch (e) { toast(e.message, true); }
  } }, "Guardar como PBIP…"), h("button", { id: "sa-pbix", title: "Archivo de informe: modelo con datos, relaciones, medidas e informe", onclick: () => PBFILE.saveTyped("pbix", m) }, "Guardar como .pbix…"), h("button", { id: "sa-pbit", title: "Plantilla de informe: modelo, consultas de Binam Queries e informe, sin datos", onclick: () => PBFILE.saveTyped("pbit", m) }, "Guardar como plantilla (.pbit)…"), h("button", { onclick: () => m.remove() }, "Cancelar"));
};

/* ---------- Introducir datos ---------- */
ACT.enter = () => {
  const nm = h("input", { id: "en-name", value: "Tabla" + (S.model.tables.length + 1), style: "width:100%" });
  const sep = h("select", { id: "en-sep" }, [[",", "Coma"], [";", "Punto y coma"], ["\t", "Tabulación"]].map(([v, t]) => h("option", { value: v, selected: v === OPT.csvSep }, t)));
  const ta = h("textarea", { id: "en-text", rows: 10, style: "width:100%;font-family:Consolas,monospace", placeholder: "Columna1,Columna2\n1,a\n2,b" });
  const err = h("div", { class: "md-err" });
  const m = dlg("Crear tabla", [h("label", {}, "Nombre"), nm, h("label", {}, "Delimitador"), sep, h("label", {}, "Datos (primera fila = encabezados)"), ta, err], []);
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "en-ok", onclick: async () => {
    const q = (x) => (/[",\n]/.test(x) ? '"' + x.replace(/"/g, '""') + '"' : x), d = sep.value;
    const csv = ta.value.trim().split(/\r?\n/).map((l) => (d === "," ? l : l.split(d).map(q).join(","))).join("\n");
    if (!csv || !nm.value.trim()) { err.textContent = "Escribe un nombre y al menos la fila de encabezados."; return; }
    try { S.model = await api("POST", "/api/import/csv?name=" + encodeURIComponent(nm.value.trim()) + "&culture=" + encodeURIComponent(navigator.language || "en-US"), csv); S.dataTable = nm.value.trim(); renderAll(); m.remove(); toast("Tabla creada"); } catch (e) { err.textContent = e.message; }
  } }, "Cargar"), h("button", { onclick: () => m.remove() }, "Cancelar"));
};

/* ---------- Obtener datos (ventana nueva de Desktop 2.159, notes/08-inicio-medido.md §2) ---------- */
const CLOUD_MSG = "Requiere una conexión a un servicio en la nube que Binam Data no incluye (Fabric o Power Platform). Binam Data es local y no usa cuentas.";
const GD = GDX.SRC, GD_CATS = GDX.CATS, GD_HOME = GDX.HOME_CARDS, GD_SIDE = GDX.SIDE; // orígenes medidos en getdata.js
/* búsqueda difusa: sin acentos ni mayúsculas, subcadena o ventana a distancia de edición pequeña (misma inicial) */
const gdNorm = (s) => String(s).normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
function gdLev(a, b) {
  let p = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) { const c = [i]; for (let j = 1; j <= b.length; j++) c[j] = Math.min(p[j] + 1, c[j - 1] + 1, p[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1)); p = c; }
  return p[b.length];
}
function gdMatch(name, query) {
  const n = gdNorm(name), s = gdNorm(query).trim();
  if (!s || n.includes(s)) return true;
  const th = s.length <= 3 ? 0 : s.length <= 6 ? 1 : 2;
  if (!th) return false;
  for (let L = s.length - 1; L <= s.length + 1; L++) for (let i = 0; i + L <= n.length; i++) if (n[i] === s[0] && gdLev(n.substr(i, L), s) <= th) return true;
  return false;
}
function gdHl(name, query) {
  const n = gdNorm(name), s = gdNorm(query).trim(), k = s ? n.indexOf(s) : -1;
  return k < 0 ? name : [name.slice(0, k), h("mark", {}, name.slice(k, k + s.length)), name.slice(k + s.length)];
}
function getData(cat = "", direct = "") {
  let page = GD_CATS.includes(cat) && cat ? "Nuevo" : "Inicio", c = GD_CATS.includes(cat) ? cat : "Todo", rtab = "Recientes";
  const q = h("input", { id: "gd-q", placeholder: "Buscar", "aria-label": "Buscar un origen de datos", style: "width:100%" });
  const side = h("div", { class: "gd-side", role: "tablist" }), main = h("div", { class: "gd-main" });
  const find = (n) => GD.find((r) => r[1] === n);
  // icono por nombre para los orígenes habituales (getdata.js asigna «db» a casi todos); el resto conserva su icono
  const GD_ICO = { "XML": "qext", "JSON": "qfunc", "Parquet": "qtable", "Página web": "globe", "API web": "globe", "Flujos de datos": "automate",
    "Flujos de datos (heredado)": "automate", "Script de Python": "qPy", "Script de R": "qR", "Consulta en blanco": "newpage",
    "Tabla en blanco": "table", "Lista de SharePoint": "folder", "Lista de SharePoint Online": "folder", "Carpeta de SharePoint": "folder",
    "OData": "qfiles", "Datos de ejemplo": "samples", "Entrada de datos": "enter", "Libro de Excel": "excel" };
  const gdIco = (r) => fileIcon(SOURCE_FILE_ICON[r[1]], 24, true) || ico(GD_ICO[r[1]] || r[2], 24);
  // Desktop: un clic en el origen abre su ficha «Conectarse a un origen de datos» (no hay botón Conectar en esta ventana)
  const tile = (r, cls, s = "") => h("button", { class: cls, "data-n": r[1], title: r[1], onclick: () => (r[4] === "blank" || r[4] === "tblank" ? nav(r[1]) : openFicha(r)) }, gdIco(r), h("span", { class: "gd-n" }, gdHl(r[1], s), r[5] ? h("em", { class: "gd-pv" }, r[5]) : null), h("span", { class: "gd-c" }, r[0]));
  const tabs = () => h("div", { class: "gd-tabs", role: "tablist" }, ["Recientes", "Favoritos"].map((t) => h("button", { class: "gd-tab" + (t === rtab ? " on" : ""), role: "tab", onclick: () => { rtab = t; draw(); } }, t)));
  const recents = () => { const rc = window.HOME ? HOME.recent() : []; return rtab === "Favoritos" || !rc.length ? [h("p", { class: "muted pad", id: "gd-norecent" }, "Aún no hay datos recientes.")] : rc.map((t, i) => h("button", { class: "gd-rc", onclick: () => { m.remove(); HOME.open(i); } }, ico("recent", 20), h("span", { class: "gd-n" }, t))); };
  const more = (id, to) => h("button", { class: "ghost link gd-vm", id, onclick: () => nav(to) }, "Ver más →");
  const sec = (t, link) => h("div", { class: "gd-sh" }, h("h3", {}, t), link);
  let nextGo = null;
  const draw = () => {
    nextGo = null;
    const s = q.value.trim(); if (s) page = "Nuevo";
    side.replaceChildren(...GD_SIDE.map((x) => h("button", { class: "gd-sb" + (x === page ? " on" : ""), role: "tab", "data-p": x, onclick: () => nav(x) }, x)));
    const body = [];
    if (page === "Inicio") {
      body.push(h("h2", {}, "Elegir origen de datos"), q, sec("Nuevos orígenes", more("gd-more", "Nuevo")), h("div", { class: "gd-grid" }, GD_HOME.map((n) => tile(find(n), "gd-card"))),
        sec("Datos recientes (vista previa)", more("gd-more-rec", "Datos recientes")), h("div", { class: "gd-box" }, tabs(), h("div", { class: "gd-rec" }, recents())),
        sec("Catálogo de OneLake", more("gd-more-ol", "Catálogo de OneLake")), h("div", { class: "gd-box gd-ol" }, h("p", { class: "muted pad" }, "Requiere iniciar sesión: " + CLOUD_MSG)));
    } else if (page === "Nuevo") {
      const items = GD.filter((r) => (c === "Todo" || r[0] === c) && (!s || gdMatch(r[1], s)));
      body.push(h("h2", {}, "Nuevo origen"), q, h("div", { class: "gd-cats" }, GD_CATS.map((x) => h("button", { class: "gd-cat" + (x === c ? " on" : ""), "data-cat": x, onclick: () => { c = x; draw(); } }, x))),
        h("div", { class: "gd-grid gd-list", id: "gd-list" }, items.length ? items.map((r) => tile(r, "gd-it", s)) : [h("p", { class: "muted pad" }, "Ningún origen coincide con la búsqueda.")]));
    } else if (page === "Datos recientes") body.push(h("h2", {}, "Datos recientes"), tabs(), h("div", { class: "gd-rec" }, recents()));
    else if (page === "Tabla en blanco" || page === "Consulta en blanco") { const pg = GDX.blankPage(page, m); body.push(pg.el); nextGo = pg.go; }
    else body.push(h("h2", {}, "Catálogo de OneLake"), h("p", { class: "muted pad" }, CLOUD_MSG));
    main.replaceChildren(...body);
    gnext.hidden = !nextGo; gnext.onclick = nextGo;
    if (s && document.activeElement !== q) { q.focus(); q.setSelectionRange(q.value.length, q.value.length); }
  };
  function nav(x) {
    page = x; q.value = ""; draw();
  }
  let saved = null;
  function openFicha(r) {
    const mb = m.querySelector(".md-b"), mf = m.querySelector(".md-f");
    if (!saved) saved = [[...mb.childNodes], [...mf.childNodes]];
    GDX.ficha(m, r, () => { mb.replaceChildren(...saved[0]); mf.replaceChildren(...saved[1]); saved = null; page = "Inicio"; q.value = ""; draw(); });
  }
  q.addEventListener("input", () => { if (!q.value.trim() && page === "Nuevo" && !cat) page = "Inicio"; draw(); });
  const m = dlg("Obtener datos (Binam Queries)", [h("div", { class: "gd2" }, side, main)], [], "wide gdbox");
  const gnext = h("button", { class: "primary", id: "gdf-next", hidden: true }, "Siguiente");
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { id: "gd-cancel", onclick: () => m.remove() }, "Cancelar"), gnext);
  draw(); q.focus();
  if (direct === "Catálogo de OneLake" || direct === "Consulta en blanco" || direct === "Tabla en blanco") nav(direct); else if (direct) { const r = find(direct); if (r) openFicha(r); }
}
ACT.getdata = (c) => getData(GD_CATS.includes(c) ? c : "", GD_CATS.includes(c) ? "" : c || "");
ACT.csv = () => getData("Todo");

/* ---------- Opciones y configuración ---------- */
const NOTE = (t) => ({ t: "note", label: t });
const OPTS = {
  GLOBAL: {
    General: [{ t: "check", k: "ribbonMin", label: "Iniciar con la cinta de opciones contraída" }, { t: "check", k: "ribbonCompact", label: "Usar la cinta de opciones simplificada (una sola línea)" }, { t: "check", k: "statusbar", label: "Mostrar la barra de estado" }, { t: "check", k: "grid", label: "Mostrar líneas de cuadrícula al abrir" }, NOTE("Idioma de la interfaz: español (fijo en Binam Data).")],
    "Carga de datos": [{ t: "check", k: "autoDate", label: "Fecha y hora automáticas: habilitar para los archivos nuevos" }, { t: "select", k: "csvSep", label: "Delimitador predeterminado al introducir datos", opts: [[",", "Coma"], [";", "Punto y coma"], ["\t", "Tabulación"]] }, NOTE("Los tipos de columna se detectan siempre a partir de los valores cargados.")],
    // Opciones medidas en Desktop 2.160 (notes/46 §1): «Editor de Power Query», «DirectQuery», «Script de R», «Creación de scripts de Python»
    "Editor de Binam Queries": [
      { t: "h", label: "Diseño" },
      { t: "check", k: "pqQueryPanel", label: "Mostrar el panel de configuración de consulta" },
      { t: "check", k: "pqFormulaBar", label: "Mostrar la barra de fórmulas" },
      { t: "h", label: "Vista previa de datos" },
      { t: "check", k: "pqMonoPreview", label: "Mostrar el contenido de la vista previa con una fuente monoespaciada" },
      { t: "check", k: "pqWhitespace", label: "Mostrar los caracteres de espacio en blanco y nueva línea" },
      { t: "h", label: "Fórmula" },
      { t: "check", k: "pqIntellisense", label: "Habilite M Intellisense en la barra de fórmulas, el editor avanzado y el cuadro de diálogo de columna personalizada. (Editor de Binam Queries heredado)" },
    ],
    DirectQuery: [
      NOTE("Binam Data recupera en vivo las tablas DirectQuery de SQL Server con topes (no es el motor de Desktop). Los ajustes de abajo se guardan en el servidor local."),
    ],
    // Las páginas de scripts las dibuja options_script.js (contrato /api/scripting/*); aquí solo va el botón de la lista
    "Script de R": [NOTE("Los ajustes de scripts de R se cargan desde el servidor local de Binam Data.")],
    "Creación de scripts de Python": [NOTE("Los ajustes de scripts de Python se cargan desde el servidor local de Binam Data.")],
    Seguridad: [NOTE("Las URL de ayuda se abren en una pestaña nueva sin referrer.")],
    Privacidad: [NOTE("Binam Data no recopila telemetría."), { t: "btn", label: "Leer la política de privacidad…", act: () => ACT.privacy() }],
    "Configuración regional": [NOTE("Idioma de la interfaz: español."), NOTE(`Los números usan el formato regional de Windows (${NUM_LOC}); cámbialo en Configuración de Windows > Hora e idioma > Idioma y región y reinicia Binam Data.`)],
    Actualizaciones: [],
    "Uso y datos de diagnóstico": [NOTE("No se recopila ningún dato de uso ni de diagnóstico.")],
  },
  "ARCHIVO ACTUAL": {
    "Carga de datos ": [{ t: "check", k: "autoDateFile", label: "Fecha y hora automáticas para el archivo actual (tablas LocalDateTable ocultas)" }, NOTE("Las consultas se actualizan al pulsar Actualizar o Cerrar y aplicar.")],
    "Configuración de página": [NOTE("Tamaño de página: 16:9 (1280 × 720 px).")],
    "Configuración de informes": [NOTE("Las interacciones entre visuales se configuran por visual (Formato > Editar interacciones).")],
    "Seguridad ": [NOTE("Los roles de seguridad a nivel de fila se definen en Modelado > Administrar roles y se prueban con Ver como.")],
  },
};
function optionsDialog(first = "General") {
  let cur = first;
  // Borrador: las casillas no tocan OPT hasta Aceptar; Cancelar, Escape y × lo descartan.
  const draft = { ...OPT };
  const left = h("div", { class: "op-l" }), right = h("div", { class: "op-r" });
  const draw = () => {
    left.replaceChildren(...Object.entries(OPTS).flatMap(([g, cs]) => [h("div", { class: "op-g" }, g), ...Object.keys(cs).map((c) => h("button", {
      class: "op-c" + (c === cur ? " on" : ""), "data-c": c,
      onclick: () => { cur = c; draw(); left.querySelector(".op-c.on").focus(); },
    }, c.trim()))]));
    const spec = Object.values(OPTS).map((cs) => cs[cur]).find(Boolean) || [];
    right.replaceChildren(h("h2", {}, cur.trim()), ...spec.map((s) => s.t === "check" ? optionSwitch(s.label, h("input", { type: "checkbox", "data-k": s.k, checked: !!draft[s.k], onchange: (e) => (draft[s.k] = e.target.checked) }))
      : s.t === "select" ? h("label", { class: "op-row" }, s.label, h("select", { "data-k": s.k, onchange: (e) => (draft[s.k] = e.target.value) }, s.opts.map(([v, t]) => h("option", { value: v, selected: draft[s.k] === v }, t))))
        : s.t === "h" ? h("h3", { style: "margin:14px 0 2px" }, s.label)
          : s.t === "btn" ? h("button", { onclick: s.act }, s.label) : h("p", { class: "muted" }, s.label)));
    if (cur === "Actualizaciones") VERSION.opciones(right);
  };
  const m = dlg("Opciones", [h("div", { class: "op" }, left, right)], [], "wide opbox");
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "op-ok", onclick: (e) => accept(e.currentTarget) }, "Aceptar"), h("button", { onclick: () => m.remove() }, "Cancelar"));
  // Ajustes del servidor o del modelo que también esperan a Aceptar (hier.js, dq.js): clave -> función que guarda y lanza si falla.
  m.pending = new Map();
  async function accept(ok) {
    ok.disabled = true;
    try {
      for (const commit of m.pending.values()) await commit();
      const next = { ...OPT, ...draft };
      delete next.autoDateFile; // vive en el modelo, no en las preferencias
      const gridChanged = !!next.grid !== !!OPT.grid;
      if (!saveOpt(next)) throw new Error("No se pudieron guardar las opciones en este equipo.");
      Object.assign(OPT, next);
      applyOpt();
      if (gridChanged) {
        $("#canvas").classList.toggle("grid", S.grid = !!OPT.grid);
        document.querySelectorAll('.rbtn[data-act="grid"] .cbx').forEach((c) => c.classList.toggle("on", S.grid));
      }
      m.remove(); toast("Opciones guardadas");
    } catch (err) { ok.disabled = false; toast(err.message, true); }
  }
  draw();
}
ACT.options = (c) => optionsDialog(c || "General");

/* ---------- Temas ---------- */
const THEMES = [
  { n: "Predeterminado", bg: "#fff", c: ["#2f80ed", "#1b3a8c", "#f2994a", "#27ae9a", "#c8453c"] },
  { n: "Oscuro", bg: "#2b2b2b", c: ["#3a7ed8", "#7a5bd6", "#e0527f", "#f2a03d", "#27ae9a"] },
  { n: "Gris", bg: "#fff", c: ["#605e5c", "#8a8886", "#a19f9d", "#c8c6c4", "#323130"] },
  { n: "Vivo", bg: "#fff", c: ["#4f81e0", "#7a5bd6", "#e0527f", "#f2a03d", "#27ae9a"] },
  { n: "Noche", bg: "#252423", c: ["#3a7ed8", "#e0527f", "#f2a03d", "#27ae9a", "#7a5bd6"] },
  { n: "Pastel", bg: "#fff", c: ["#e0527f", "#7bc27a", "#4f81e0", "#f2c811", "#9b8bd6"] },
  { n: "Arena", bg: "#f6f1e6", c: ["#c08a00", "#27ae9a", "#4f81e0", "#c8453c", "#7a5bd6"] },
];
window.THEMES_UI = THEMES;
function applyTheme() {
  const t = S.report && (S.report.themeCustom || THEMES[S.report.theme || 0]); if (!t) return;
  const cv = $("#canvas"); if (!cv) return;
  t.c.forEach((c, i) => cv.style.setProperty("--c" + (i + 1), c));
  cv.style.background = t.bg; window.PGF && PGF.paint();
}
function setTheme(i) { S.report.theme = i; delete S.report.themeCustom; saveReport(); applyTheme(); renderCanvas(); syncThemeBtns(); }
const syncThemeBtns = () => document.querySelectorAll(".thm[data-i]").forEach((b) => b.classList.toggle("on", !S.report.themeCustom && +b.dataset.i === (S.report.theme || 0)));
ACT.theme = (i) => setTheme(+i);
ACT.themegal = () => {
  const m = dlg("Temas", [h("div", { class: "th-grid" }, THEMES.map((t, i) => h("button", { class: "th-it", "data-i": i, onclick: () => { setTheme(i); m.remove(); } }, themeSw(t, i), h("span", {}, t.n))))], []);
  m.querySelector(".md-f").append(h("span", { class: "sp" }), closeBtn(m, "Cancelar"));
};
ACT.themesave = () => { const t = S.report.themeCustom || THEMES[S.report.theme || 0]; saveFile("tema.json", "application/json", JSON.stringify({ name: t.n, dataColors: t.all || t.c, background: t.bg }, null, 2)); };
ACT.themeload = () => {
  const f = h("input", { type: "file", accept: ".json", onchange: async () => {
    try { const j = JSON.parse(await f.files[0].text()); if (!Array.isArray(j.dataColors) || j.dataColors.length < 2) throw new Error("El tema no tiene dataColors."); const c = j.dataColors.slice(0, 5); while (c.length < 5) c.push(c[0]); S.report.themeCustom = { n: j.name || "Personalizado", bg: j.background || "#fff", c, all: j.dataColors.filter((x) => /^#[0-9a-f]{6}$/i.test(x)) }; if (S.report.themeCustom.all.length < 2) delete S.report.themeCustom.all; saveReport(); applyTheme(); renderCanvas(); syncThemeBtns(); toast("Tema importado"); } catch (e) { toast(e.message, true); }
  } });
  f.click();
};
const themeSw = (t, i) => h("span", { class: "thm", style: "background:" + t.bg, "data-i": i }, h("i", {}, "Aa"), h("b", {}, t.c.slice(0, 4).map((c) => h("u", { style: "background:" + c }))));

/* ---------- ribbon actions that map onto interact.js / app functions ---------- */
const IXA = (n, ...a) => window.IX && IX.act[n] && IX.act[n](...a);
const selV = () => (S.sel ? visual(S.sel) : null);
function popmenu(items) {
  document.querySelectorAll(".mdl-menu").forEach((x) => x.remove());
  const r = (window.event?.target?.closest?.(".rbtn") || document.body).getBoundingClientRect();
  const m = h("div", { class: "mdl-menu", style: `left:${r.left}px;top:${r.bottom}px` }, items.map(([t, fn]) => h("button", { onclick: () => { m.remove(); fn(); } }, t)));
  document.body.append(m);
  setTimeout(() => document.addEventListener("click", () => m.remove(), { once: true }), 0);
}
Object.assign(ACT, {
  cpfmt: () => { if (S.view === "report") IX.brushToggle(); },
  copy: () => { if (S.view === "report" && S.sel) IXA("copy"); IX.syncClip(); }, cut: () => { if (S.view === "report" && S.sel) { IXA("copy"); IXA("del"); } IX.syncClip(); }, paste: () => { if (S.view === "report" && IX.clip) IXA("paste"); IX.syncClip(); },
  front: () => IXA("front"), back: () => IXA("back"), lock: () => IXA("lock"), group: () => IXA("group"), ungroup: () => IXA("ungroup"),
  align: () => popmenu([["Alinear a la izquierda", "l"], ["Centrar", "c"], ["Alinear a la derecha", "r"], ["Alinear en la parte superior", "t"], ["Alinear en el medio", "m"], ["Alinear en la parte inferior", "b"]].map(([t, k]) => [t, () => IXA("align", k)])),
  dist: () => popmenu([["Distribuir horizontalmente", "h"], ["Distribuir verticalmente", "v"]].map(([t, k]) => [t, () => IXA("dist", k)])),
  fmtpane: () => { const p = $("#pane-viz"); p.classList.remove("collapsed"); S.vtab = "format"; renderViz(); applyZoom(); },
  // Formato > Texto alternativo: abre Formato del visual > General con la sección «Texto alternativo» desplegada
  alttext: () => { if (!selV()) return; $("#pane-viz").classList.remove("collapsed"); S.vtab = "format"; S.fsub = "general"; S.fopen.add("general:alt"); renderViz(); applyZoom(); const t = $("#pane-viz [data-fmt^=\"alt\"]"); if (t) t.focus(); },
  astable: () => { const v = selV(); if (v) M5.drill(v, "table"); },
  exportdata: () => { const v = selV(); if (v) IXA("export", v); },
  focusmode: () => { if (S.sel) IXA("focus", S.sel); },
  spotlight: () => { if (S.sel) IXA("spot", S.sel); },
  textbox: () => { setView("report"); const v = addVisual("textbox"); IX.editText(v.id); },
  refreshvis: () => { renderCanvas(); toast("Objetos visuales actualizados"); },
  // Herramientas de columna > Ordenar por columna: columnas de la tabla + «Ninguna»; el motor rechaza claves que no son 1:1 con la columna
  sortby: () => {
    const { table, column: c } = selectedColumn(), t = tableOf(table); if (!t || !c) return;
    const cur = ((((S.model.meta || {}).cols || {})[t.name + "[" + c + "]"]) || {}).sortby || "";
    popmenu([["Ninguna" + (cur ? "" : " ✓"), () => colSortBy(t.name, c, "")], ...t.columns.filter((x) => x.name !== c).map((x) => [x.name + (x.name === cur ? " ✓" : ""), () => colSortBy(t.name, c, x.name)])]);
  },
  // Herramientas de columna > Resumen (agregación por defecto, propiedad summarize); textos de Desktop, orden y opciones «no medido» en pantalla
  summarize: () => {
    const { table: t, column: c } = selectedColumn(); if (!t || !c) return;
    const cur = ((((S.model.meta || {}).cols || {})[t + "[" + c + "]"]) || {}).summarize || "";
    popmenu(SUMM_OPTS.slice(1).map(([v, l]) => [l + (cur === v ? " ✓" : ""), () => colSummarize(t, c, v)]));
  },
  dtab: (t) => { S.dtab = t; document.querySelectorAll("#dtabs button").forEach((x) => x.classList.toggle("on", x.dataset.dtab === t)); renderFields(); },
});

/* ---------- Inicio: menús ▾ (Obtener datos, Transformar datos, Actualizar, Orígenes recientes) y Actualizar con estado ---------- */
let ddAnchor = null;
document.addEventListener("click", (e) => {
  const b = e.target.closest(".rbtn");
  ddAnchor = b;
  if (!b || !/^(getdata|view:pq|refresh|onelake)$/.test(b.dataset.act)) return;
  const dd = !!b.querySelector(".lb > .ico-s"); // botón con ▾: Obtener datos abre su menú con cualquier clic (medido); los demás, solo con la flecha
  if (!e.target.closest(".lb > .ico-s") && !(dd && b.dataset.act === "getdata")) return;
  e.stopPropagation(); e.preventDefault();
  ddMenu(b.dataset.act === "getdata" ? "getdata" : b.dataset.act === "onelake" ? "onelake" : b.dataset.act === "refresh" ? "refresh" : "transform");
}, true);
function stMsg(t, bad = false) {
  let el = $("#st-msg");
  if (!el) { el = h("span", { id: "st-msg", role: "status", "aria-live": "polite" }); $("#st-left").after(el); }
  el.textContent = t; el.classList.toggle("bad", bad); el.hidden = !t;
  clearTimeout(stMsg.t); if (t) stMsg.t = setTimeout(() => { el.textContent = ""; el.hidden = true; }, bad ? 12000 : 6000);
}
async function refreshModel(all) {
  const n = ((S.model && S.model.queries) || []).length;
  if (!n && !Object.keys((S.model && S.model.load) || {}).length) { stMsg("No hay consultas que actualizar"); toast("No hay consultas que actualizar"); if (all) renderCanvas(); return; }
  stMsg("Actualizando " + n + (n === 1 ? " consulta…" : " consultas…"));
  try {
    S.model = await api("POST", "/api/refresh"); renderAll(); if (all) renderCanvas();
    const kept = S.model.refreshWarnings || [];
    const copy = FMT.copyNote(S.model.queries); if (copy) kept.push(copy);
    if (kept.length) { stMsg("Actualización con avisos: " + kept.join(" · "), true); toast(kept.join("\n"), true); return; }
    const t = new Date().toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    stMsg("Actualización completada (" + n + (n === 1 ? " consulta" : " consultas") + ") a las " + t); toast("Consultas actualizadas");
  } catch (e) { stMsg("Error al actualizar: " + e.message, true); toast("Error al actualizar: " + e.message, true); }
}
function ddMenu(kind) {
  document.querySelectorAll(".mdl-menu").forEach((x) => x.remove());
  const src = (n) => () => window.HOME && HOME.src(n);
  const recent = (window.HOME ? HOME.recent() : []);
  const items = {
    // medido en Desktop 2.159 (notes/27): cabeceras, ✓ de la experiencia nueva, 10 orígenes comunes, enlace a aplicaciones de plantilla y Más…
    getdata: [["#Obtener datos (versión preliminar)"], ["✓ Nueva experiencia de Binam Queries", () => {}, "Binam Data solo incluye la experiencia nueva"], ["#Orígenes de datos comunes"],
      ...["Libro de Excel", "Modelos semánticos", "Flujos de datos", "Dataverse", "SQL Server", "Analysis Services", "Texto o CSV", "Web", "Fuente OData"].map((t) => [t, () => getData("", GDX.MENU_SRC[t])]), ["Consulta en blanco", () => getData("", "Consulta en blanco")],
      ["-"], ["Aplicaciones de plantilla de informe ↗", () => info("Aplicaciones de plantilla de informe", CLOUD_MSG)], ["-"], ["Más…", () => getData()]],
    onelake: [["#Catálogo de OneLake"], ...GDX.ONELAKE.map((t) => [t, () => getData("", "Catálogo de OneLake")])],
    // textos medidos en Desktop 2.159 (notes/08-inicio-medido.md §3); "Editar parámetros" se activa con parámetros (Desktop los desactiva sin ellos), "Editar variables" no tiene equivalente
    transform: [["Transformar datos", () => setView("pq")], ["Configuración de origen de datos", () => HOME.settings()], ["Editar parámetros", HOME.hasParams() ? () => HOME.params() : null], ["Editar variables", null]],
    refresh: [["Esquema y datos", () => refreshModel(true)], ["Esquema", () => refreshModel(false)], ["Datos", () => refreshModel(true)], ["#Propio de Binam Data"], ["Programar actualización…", () => programarActualizacion()]],
    recent: [...recent.map((t, i) => [t, () => HOME.open(i)]), ["Más…", () => GDX.recentDlg(dlg)]],
    morevisuals: [["De AppSource", null, CLOUD_MSG], ["De mis archivos", () => pickViz()]],
  }[kind];
  const r = (ddAnchor || document.body).getBoundingClientRect();
  const m = h("div", { class: "mdl-menu", role: "menu", "data-menu": kind, style: `left:${r.left}px;top:${r.bottom}px` }, items.map(([t, fn, tip]) => (t === "-" ? h("hr", {}) : t[0] === "#" ? h("div", { class: "mdl-mh" }, t.slice(1)) : h("button", { role: "menuitem", disabled: !fn, title: tip || "", onclick: () => { m.remove(); fn(); } }, t))));
  document.body.append(m);
  setTimeout(() => document.addEventListener("click", () => m.remove(), { once: true }), 0);
}
ACT.refresh = () => refreshModel(false);
ACT.onelake = () => getData("", "Catálogo de OneLake");
function pickViz() { CustomVisual.pick(); }

/* ---------- contextual tabs ---------- */
const FMT_TAB = () => [
  G("Interacciones", R("Editar\ninteracciones", "selection", "editint", "big")),
  G("Organizar", R("Traer al\nfrente", "pagebg", "front", "big"), R("Enviar al\nfondo", "wallpaper", "back", "big"), R("Alinear", "pagesize", "align", "big dd"), R("Distribuir", "pageview", "dist", "big dd"), R("Agrupar", "newpage2", "group", "big"), R("Desagrupar", "newpage2", "ungroup", "big"), R("Bloquear", "lockfile", "lock", "big")),
  G("Propiedades", R("Dar formato al\nobjeto visual", "palette", "fmtpane", "big"), R("Panel de\nselección", "selection", "pane2:sel", "big"), R("Texto\nalternativo", "textbox", "alttext", "big")),
];
const DET_TAB = () => [
  G("Datos", R("Mostrar como\ntabla", "tablevis", "astable", "big"), R("Exportar\ndatos", "upload", "exportdata", "big"), D("Ver\nregistros", "table")),
  G("Detalles", R("Modo de\nenfoque", "fit", "focusmode", "big"), R("Resaltar", "spark", "spotlight", "big"), R("Actualizar\nvisual", "refresh", "refreshvis", "big")),
];
const selectedColumn = () => S.view === "report" ? S.reportField || {} : { table: S.dataTable, column: S.dataCol };
const selectedMeasure = () => S.view === "report" ? S.reportField?.name : S.cmeas;
const colName = () => h("div", { class: "rname" }, ico("tag", 16), h("label", {}, "Nombre"), h("input", { readonly: true, "aria-label": "Nombre de la columna", value: selectedColumn().column || "" }));
const colTypeBox = () => { const { table, column } = selectedColumn(), t = tableOf(table)?.columns.find((c) => c.name === column); return h("div", { class: "rname" }, h("label", {}, "Tipo de datos"), h("input", { readonly: true, "aria-label": "Tipo de datos", value: { number: "Número decimal", text: "Texto", date: "Fecha", bool: "Verdadero/Falso" }[t?.type] || "" })); };
const COL_TAB = () => [G("Estructura", colName, colTypeBox), relaciones(), G("Cálculos", R("Nueva\nmedida", "calc", "newmeasure", "big"), R("Medida\nrápida", "bolt", "qm", "big"), R("Nueva\ncolumna", "newcol", "newcol", "big"), R("Nueva\ntabla", "newtable", "newtable", "big")), G("Propiedades", R("Resumen", "calc", "summarize", "big dd")), G("Ordenar", R("Ordenar por\ncolumna", "table", "sortby", "big dd"))];
const MEA_TAB = () => [G("Estructura", () => h("div", { class: "rname" }, ico("tag", 16), h("label", {}, "Nombre"), h("input", { readonly: true, "aria-label": "Nombre de la medida", value: selectedMeasure() || "" })),
  () => h("div", { class: "rname" }, h("label", {}, "Tabla de inicio"), h("input", { readonly: true, "aria-label": "Tabla de inicio", value: S.model.measures.find((m) => m.name === selectedMeasure())?.home || "" }))), relaciones(),
  G("Cálculos", R("Nueva\nmedida", "calc", "newmeasure", "big"), R("Medida\nrápida", "bolt", "qm", "big")), G("Formato", D("Formato", "abc", "big dd"))];
CTXX = (ctx) => {
  const sel = S.view === "report" && S.sel && selV();
  const tabs = ctx === "report" && sel ? [["Formato", FMT_TAB], ...(sel.type === "textbox" ? [] : [["Datos y detalles", DET_TAB]])] : [];
  if ((ctx === "table" && S.dataCol) || (ctx === "report" && S.reportField?.kind === "column" && colInfo(S.reportField))) {
    tabs.push(["Herramientas de columna", COL_TAB]);
  }
  if ((ctx === "report" || ctx === "model") && S.model?.measures.some((m) => m.name === selectedMeasure())) {
    tabs.push(["Herramientas de medida", MEA_TAB]);
  }
  return tabs;
};
ACT.selectDataField = (f) => {
  const measure = f.kind === "measure" && S.model.measures.find((m) => m.name === f.name);
  if (S.view === "report") {
    S.reportField = f;
    S.fieldSel = measure ? measure.home : f.table;
    MST.tab = measure ? "Herramientas de medida" : "Herramientas de columna";
    setMenu(S.view);
  } else if (S.view === "model") {
    S.cmeas = measure ? measure.name : null;
    const table = measure ? measure.home : f.table;
    if (tableOf(table)) MDL.select({ k: measure ? "meas" : "col", t: table, c: measure ? f.name : f.column });
  }
};
let ctxKey = "", pendKey = "";
function refreshCtx() {
  if (!S.report || !S.model || !MST.ctx) return;
  const k = S.view + "|" + (S.view === "report" ? S.sel : "") + "|" + (S.view === "data" ? S.dataCol + S.dataTable : "") + "|" + (S.view === "model" ? S.cmeas : "");
  if (k === ctxKey) { pendKey = k; return; }
  if (k !== pendKey) { pendKey = k; return; } // selection must be stable for two polls (renders flicker S.sel)
  ctxKey = k; setMenu(S.view);
}
setInterval(refreshCtx, 200);
document.addEventListener("binam:view", () => { ctxKey = ""; });
// column header in the table view / measure in the field list select the matching tool tab
document.addEventListener("click", (e) => {
  const th = e.target.closest("#datapreview th");
  if (th && S.view === "data") { S.dataCol = th.textContent.trim(); document.querySelectorAll("#datapreview th").forEach((x) => x.classList.toggle("on", x === th)); }
  if (e.target.closest("#mdl-diagram")) S.cmeas = null;
  if (S.reportField && e.target.closest("#canvaswrap")) { S.reportField = null; setMenu(S.view); }
}, true);
document.addEventListener("binam:view", (e) => { if (e.detail !== "data") S.dataCol = null; if (e.detail !== "model") S.cmeas = null; if (e.detail !== "report") S.reportField = null; });

/* ---------- TMDL view ---------- */
const TQ = (n) => (/^[\p{L}_][\p{L}\p{N}_]*$/u.test(n) ? n : "'" + n.replace(/'/g, "''") + "'");
const TT = { number: "double", int64: "int64", decimal: "double", currency: "decimal", percentage: "double", date: "dateTime", datetime: "dateTime", time: "dateTime", datetimezone: "dateTime", text: "string", bool: "boolean" };
// sin `only`, el modelo entero; las tablas automáticas de fecha no se escriben
const autoDate = (n) => /^(LocalDateTable|DateTableTemplate)_/i.test(n);
function toTmdl(model, only) {
  const out = [], mt = model.meta || {}, syn = (o) => (o && o.syn && o.syn.length ? ["\t\tannotation OpenBI_Synonyms = " + o.syn.join(", ")] : []); // Desktop keeps synonyms in the culture's linguistic metadata (not measured)
  for (const t of model.tables.filter((x) => (only ? x.name === only : !autoDate(x.name)))) {
    const ti = (mt.tables || {})[t.name] || {};
    out.push("table " + TQ(t.name));
    if (ti.date) out.push("\tdataCategory: Time");
    out.push(...(ti.syn && ti.syn.length ? ["\tannotation OpenBI_Synonyms = " + ti.syn.join(", ")] : []), "");
    for (const c of t.columns) {
      const ci = (mt.cols || {})[`${t.name}[${c.name}]`] || {};
      out.push("\tcolumn " + TQ(c.name), "\t\tdataType: " + (TT[c.dtype || c.type] || "string"));
      if (ti.date === c.name) out.push("\t\tisKey");
      if (ci.cat) out.push("\t\tdataCategory: " + ci.cat);
      out.push("\t\tsummarizeBy: " + (c.type === "number" ? "sum" : "none"), "\t\tsourceColumn: " + c.name);
      if (ci.folder) out.push("\t\tdisplayFolder: " + ci.folder);
      out.push(...syn(ci), "");
    }
    for (const m of model.measures.filter((x) => x.home === t.name)) {
      const ex = m.expression.trim(), mi = (mt.measures || {})[m.name] || {};
      out.push(/\n/.test(ex) ? "\tmeasure " + TQ(m.name) + " =" : "\tmeasure " + TQ(m.name) + " = " + ex);
      if (/\n/.test(ex)) out.push(...ex.split("\n").map((l) => "\t\t\t" + l.trimEnd()));
      if (mi.folder) out.push("\t\tdisplayFolder: " + mi.folder);
      out.push(...syn(mi), "");
    }
  }
  model.relationships.filter((r) => !only && !autoDate(r.from[0]) && !autoDate(r.to[0])).forEach((r, i) => {
    out.push("relationship rel" + (i + 1), "\tfromColumn: " + TQ(r.from[0]) + "." + TQ(r.from[1]), "\ttoColumn: " + TQ(r.to[0]) + "." + TQ(r.to[1]));
    if (r.both) out.push("\tcrossFilteringBehavior: bothDirections");
    if (!r.active) out.push("\tisActive: false");
    out.push("");
  });
  return out.join("\n").replace(/\s+$/, "") + "\n";
}
const unq = (s) => { s = s.trim(); return s[0] === "'" ? s.slice(1, -1).replace(/''/g, "'") : s; };
const refOf = (s) => { const m = s.trim().match(/^('(?:[^']|'')+'|[^.]+)\.(.+)$/); return m ? [unq(m[1]), unq(m[2])] : null; };
// parse the script into the objects Binam Data can apply (measures, relationships) and a list of problems
function parseTmdl(src) {
  const lines = src.split(/\r?\n/), res = { measures: [], rels: [], problems: [], tables: new Set() };
  let table = null, i = 0;
  const ind = (l) => l.match(/^\t*/)[0].length;
  while (i < lines.length) {
    const l = lines[i], t = l.trim(), n = i + 1; i++;
    if (!t || t.startsWith("///") || t.startsWith("//")) continue;
    if (ind(l) === 0) {
      let m;
      if ((m = t.match(/^(?:createOrReplace|create)$/))) continue;
      if ((m = t.match(/^table\s+(.+)$/))) { table = unq(m[1]); res.tables.add(table); continue; }
      if ((m = t.match(/^relationship\s+(.+)$/))) {
        const r = { from: null, to: null, both: false, active: true, line: n };
        while (i < lines.length && (!lines[i].trim() || ind(lines[i]) > 0)) { const p = lines[i].trim(); i++; let q; if ((q = p.match(/^fromColumn:\s*(.+)$/))) r.from = refOf(q[1]); else if ((q = p.match(/^toColumn:\s*(.+)$/))) r.to = refOf(q[1]); else if (/^crossFilteringBehavior:\s*bothDirections/.test(p)) r.both = true; else if (/^isActive:\s*false/.test(p)) r.active = false; }
        if (!r.from || !r.to) res.problems.push(`Línea ${n}: la relación necesita fromColumn y toColumn con formato Tabla.Columna.`); else res.rels.push(r);
        continue;
      }
      table = null; res.problems.push(`Línea ${n}: objeto no reconocido «${t.split(/\s/)[0]}».`); continue;
    }
    let m;
    if (ind(l) === 1 && (m = t.match(/^measure\s+((?:'(?:[^']|'')+'|[^=\s]+)(?:\s+[^=]*?)?)\s*=\s*(.*)$/))) {
      let ex = m[2];
      if (!ex) { const b = []; while (i < lines.length && (!lines[i].trim() || ind(lines[i]) > 1)) { b.push(lines[i].replace(/^\t{3}/, "")); i++; } ex = b.join("\n").trim(); }
      else while (i < lines.length && ind(lines[i]) > 2 && !/^\s*\w+:/.test(lines[i])) { ex += "\n" + lines[i].trim(); i++; }
      if (!table) res.problems.push(`Línea ${n}: la medida debe estar dentro de una tabla.`); else res.measures.push({ name: unq(m[1].trim()), home: table, expression: ex, line: n });
      while (i < lines.length && ind(lines[i]) > 1) i++;
      continue;
    }
    if (ind(l) === 1 && /^(column|partition|hierarchy)\s/.test(t)) res.cols = (res.cols || 0) + 1;
  }
  return res;
}
async function applyTmdl(dry) {
  const src = $("#tmdl-text").value, p = parseTmdl(src), log = [], bad = [...p.problems];
  const mm = S.model.measures, tbl = (n) => S.model.tables.some((t) => t.name === n);
  for (const t of p.tables) if (!tbl(t)) bad.push(`Tabla «${t}»: crear tablas desde TMDL no está soportado; usa Binam Queries o Nueva tabla.`);
  for (const m of p.measures) {
    if (!tbl(m.home)) continue;
    const cur = mm.find((x) => x.name === m.name);
    if (cur && cur.home === m.home && cur.expression.trim() === m.expression.trim()) continue;
    try { const v = await api("POST", "/api/measures/validate", { name: m.name, home: m.home, expression: m.expression }); if (!v.ok) { bad.push(`Medida «${m.name}» (línea ${m.line}): ${v.error}`); continue; } } catch (e) { bad.push(e.message); continue; }
    log.push({ k: "m", txt: (cur ? "Reemplazar" : "Crear") + " medida " + m.name, run: () => api("POST", "/api/measures", { name: m.name, home: m.home, expression: m.expression }) });
  }
  for (const r of p.rels) {
    const ok = (c) => S.model.tables.find((t) => t.name === c[0])?.columns.some((x) => x.name === c[1]);
    if (!ok(r.from) || !ok(r.to)) { bad.push(`Relación (línea ${r.line}): columna inexistente.`); continue; }
    if (S.model.relationships.some((x) => x.from.join() === r.from.join() && x.to.join() === r.to.join())) continue;
    log.push({ k: "r", txt: `Crear relación ${r.from.join("[")}] → ${r.to.join("[")}]`, run: () => api("POST", "/api/relationships", { from: r.from, to: r.to, both: r.both, active: r.active }) });
  }
  const out = $("#tmdl-out"), prob = $("#tmdl-prob");
  prob.textContent = "Problemas (" + bad.length + ")";
  if (dry || bad.length) {
    out.textContent = (dry ? "Vista previa de cambios:\n" : "No se aplicó nada:\n") + (log.map((l) => " + " + l.txt).join("\n") || (bad.length ? "" : " (sin cambios)")) + (bad.length ? "\n\nProblemas:\n" + bad.map((b) => " ! " + b).join("\n") : "");
    tmdlTab("out"); return;
  }
  try { for (const l of log) S.model = await l.run(); renderAll(); $("#tmdl-text").value = toTmdl(S.model); out.textContent = log.length ? "Aplicado:\n" + log.map((l) => " + " + l.txt).join("\n") : "Sin cambios."; toast("TMDL aplicado"); } catch (e) { out.textContent = "Error: " + e.message; }
  tmdlTab("out");
}
function tmdlTab(t) { document.querySelectorAll(".tm-bt").forEach((b) => b.classList.toggle("on", b.dataset.t === t)); $("#tmdl-prob-box").hidden = t !== "prob"; $("#tmdl-out").hidden = t !== "out"; }
function tmdlGutter() { const ta = $("#tmdl-text"), n = ta.value.split("\n").length; $("#tmdl-gut").textContent = Array.from({ length: n }, (_, i) => i + 1).join("\n"); $("#tmdl-gut").scrollTop = ta.scrollTop; }
// bienvenida propia con un ejemplo comentado: hasta que haya algo que aplicar, Aplicar y Vista previa están desactivados (R82)
const TMDL_WELCOME = ["// Vista TMDL: define o cambia objetos del modelo con un script.", "// Haz doble clic en una tabla de Datos > Modelo para generar su script; en «Tablas», el del modelo entero.", "//", "// Ejemplo (quita las barras para usarlo):", "//", "// createOrReplace", "//", "// table Ventas", "//     measure 'Total' = SUM(Ventas[Cantidad])", ""].join("\n");
function tmdlSet(text) { $("#tmdl-text").value = text; tmdlGutter(); tmdlProblems(); }
function tmdlProblems() { const empty = !$("#tmdl-text").value.split(/\r?\n/).some((l) => l.trim() && !l.trim().startsWith("//")); $("#tmdl-apply").disabled = $("#tmdl-prev").disabled = empty;
  const p = parseTmdl($("#tmdl-text").value); $("#tmdl-prob").textContent = "Problemas (" + p.problems.length + ")"; $("#tmdl-prob-box").textContent = p.problems.join("\n") || "Sin problemas."; }
function buildTmdl() {
  const v = h("section", { id: "view-tmdl", class: "view" },
    h("div", { class: "tm-bar" }, h("button", { id: "tmdl-apply", class: "tm-b", onclick: () => ACT.tmdlapply() }, ico("upload", 14), "Aplicar"), h("button", { id: "tmdl-prev", class: "tm-b", onclick: () => ACT.tmdlprev() }, "Vista previa")),
    h("div", { class: "tm-ed" }, h("pre", { id: "tmdl-gut", class: "tm-gut", "aria-hidden": "true" }, "1"), h("textarea", { id: "tmdl-text", class: "tm-ta", spellcheck: false, "aria-label": "Script TMDL", wrap: "off", oninput: () => { tmdlGutter(); tmdlProblems(); }, onscroll: () => tmdlGutter(),
      onkeydown: (e) => { if (e.key === "Tab") { e.preventDefault(); document.execCommand("insertText", false, "\t"); } } })),
    h("div", { class: "tm-bot" }, h("div", { class: "tm-bts" }, h("button", { class: "tm-bt on", "data-t": "prob", id: "tmdl-prob", onclick: () => tmdlTab("prob") }, "Problemas (0)"), h("button", { class: "tm-bt", "data-t": "out", onclick: () => tmdlTab("out") }, "Salida")),
      h("pre", { id: "tmdl-prob-box", class: "tm-pre" }, "Sin problemas."), h("pre", { id: "tmdl-out", class: "tm-pre", hidden: true })),
    h("div", { class: "tm-tabs" }, h("button", { class: "tm-sc on" }, "Script 1"), h("button", { class: "tm-sc add", "aria-label": "Nuevo script", onclick: () => tmdlSet(TMDL_WELCOME) }, ico("plus", 13))));
  $("main").append(v);
}
Object.assign(ACT, {
  tmdlapply: () => applyTmdl(false), tmdlprev: () => applyTmdl(true),
  tmdlreload: (only) => tmdlSet(toTmdl(S.model, only)),
  tmdlfmt: () => { const ta = $("#tmdl-text"); ta.value = ta.value.split(/\r?\n/).map((l) => l.replace(/\s+$/, "").replace(/^( {4}|  )+/, (s) => "\t".repeat(Math.floor(s.length / (s.startsWith("    ") ? 4 : 2))))).join("\n").replace(/\n{3,}/g, "\n\n"); tmdlGutter(); },
  tmdlfind: () => {
    const f = h("input", { id: "fd-q", placeholder: "Buscar" }), r = h("input", { id: "fd-r", placeholder: "Reemplazar por" }), ta = $("#tmdl-text"), out = h("div", { class: "muted" });
    const next = () => { const i = ta.value.indexOf(f.value, ta.selectionEnd); const j = i < 0 ? ta.value.indexOf(f.value) : i; if (!f.value || j < 0) { out.textContent = "No se encontró."; return false; } ta.focus(); ta.setSelectionRange(j, j + f.value.length); out.textContent = ""; return true; };
    const m = dlg("Buscar y reemplazar", [f, r, out], []);
    m.querySelector(".md-f").append(h("button", { id: "fd-next", onclick: next }, "Buscar siguiente"), h("button", { id: "fd-all", onclick: () => { if (f.value) { ta.value = ta.value.split(f.value).join(r.value); tmdlGutter(); tmdlProblems(); out.textContent = "Reemplazado."; } } }, "Reemplazar todo"), h("span", { class: "sp" }), closeBtn(m));
  },
});
MENU.tmdl = { tabs: ["Archivo", "Inicio", "Ayuda"], def: "Inicio", panels: {
  Archivo: archivo, Ayuda: ayuda,
  Inicio: () => [G("Portapapeles", R("Pegar", "paste", "tmdlpaste", "big"), [R("Cortar", "cut", "tmdlcut", ""), R("Copia", "copy", "tmdlcopy", "")]),
    G("Edición", R("Formato", "indent", "tmdlfmt", "big"), R("Buscar", "search", "tmdlfind", "big"), R("Reemplazar", "lang", "tmdlfind", "big"), D("Paleta de\ncomandos", "abbox"))],
} };
Object.assign(ACT, {
  tmdlcopy: () => { const t = $("#tmdl-text"); navigator.clipboard?.writeText(t.value.slice(t.selectionStart, t.selectionEnd)); },
  tmdlcut: () => { const t = $("#tmdl-text"); navigator.clipboard?.writeText(t.value.slice(t.selectionStart, t.selectionEnd)); t.focus(); document.execCommand("delete"); },
  tmdlpaste: async () => { try { const x = await navigator.clipboard.readText(); $("#tmdl-text").focus(); document.execCommand("insertText", false, x); } catch { info("Pegar", "El navegador no permitió leer el portapapeles. Usa Ctrl+V dentro del editor."); } },
});
CTX_OF.tmdl = "tmdl";
let beforeTmdl;
document.addEventListener("binam:view", (e) => {
  if (e.detail === "tmdl") {
    beforeTmdl ??= S.dtab;
    ACT.dtab("model");
  } else if (beforeTmdl != null || e.detail === "report" && S.dtab !== "tables") {
    ACT.dtab(e.detail === "report" ? "tables" : beforeTmdl);
    beforeTmdl = null;
  }
  if (e.detail === "tmdl" && !$("#tmdl-text").dataset.init) { tmdlSet(TMDL_WELCOME); $("#tmdl-text").dataset.init = "1"; } });

/* ---------- boot ---------- */
document.addEventListener("DOMContentLoaded", () => {
  buildTmdl(); applyOpt();
  $("#leftnav [data-view=tmdl]")?.classList.remove("dis");
  $("#leftnav [data-view=tmdl]")?.removeAttribute("aria-disabled");
  // wrap renderCanvas so the theme survives re-renders and new pages
  const rc = window.renderCanvas; window.renderCanvas = function () { const r = rc.apply(this, arguments); applyTheme(); return r; };
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") document.querySelectorAll(".mdl-menu,.mdl-modal").forEach((x) => x.remove()); });
  loadedOpt();
});
function loadedOpt() { S.grid = !!OPT.grid; const t = setInterval(() => { if (S.report) { clearInterval(t); applyTheme(); syncThemeBtns(); $("#canvas").classList.toggle("grid", S.grid); } }, 150); }
})();

/* ---------- barra de título como Desktop (notes/53 fila 9): «Guardado por última vez: Hoy a las 3:58 p. m.» ----------
   app.js escribe «Guardado por última vez: HH:MM» tras cada guardado en el servidor; aquí se reescribe con el formato de Desktop. */
(() => {
  const el = document.querySelector("#savedat"); if (!el) return;
  const fmt = (d) => "Guardado por última vez: Hoy a las " + d.toLocaleTimeString("es-ES", { hour: "numeric", minute: "2-digit", hour12: true });
  let busy = false;
  new MutationObserver(() => { if (busy || !/^Guardado por última vez: \d{1,2}:\d{2}$/.test(el.textContent)) return; busy = true; el.textContent = fmt(new Date()); busy = false; }).observe(el, { childList: true, characterData: true, subtree: true });
  window.titleSavedLabel = fmt;
})();

/* ---------- abrir en la página activa guardada (notes/53 fila 1) ----------
   Campo que lee la interfaz: report.activePage (id, nombre o índice de la página; también se acepta report.activePageName). Si el servidor no lo entrega,
   no cambia nada: se abre en la primera página como hasta ahora. Solo se aplica una vez, al cargar. */
(() => {
  const loadAll0 = window.loadAll; if (typeof loadAll0 !== "function") return;
  let done = false;
  window.loadAll = async function () {
    const r = await loadAll0.apply(this, arguments);
    if (done || !S.report) return r; done = true;
    const ap = S.report.activePage ?? S.report.activePageName, pages = S.report.pages || [];
    const i = ap == null ? -1 : typeof ap === "number" ? ap : pages.findIndex((p) => p.id === ap || p.name === ap);
    if (i > 0 && pages[i] && S.page !== i) { S.page = i; S.sel = S.cross = null; renderAll(); }
    return r;
  };
})();
