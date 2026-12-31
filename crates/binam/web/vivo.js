"use strict";
/* Datos vivos: foto de todas las selecciones con el motor real, sitio web estático y PowerPoint interactivo
   (docs/PLAN-PPTX-VIVO.md). La foto se hace con el propio visor (web/vivo/viewer.js) en un marco oculto, así las consultas
   que se guardan son exactamente las que el visor hará después. Cargado después de export.js; globales: window.VIVO.

   CONTRATO (publicar en la web):  await VIVO.sitio({roles?}) → { sellar(password) → [{name, data: string}], bytes, avisos:[string], paginas, estados } */
(() => {
/* bytes: datos guardados (web, complemento) o imágenes (diapositivas); el cupo se reparte entre las páginas que faltan */
const LIMITS = { web: { states: 600, bytes: 14e6 }, live: { states: 400, bytes: 6e6, images: 40e6 }, slides: { states: 400, bytes: 40e6, images: 40e6 } };
const lib = () => window.VIVOLIB;
const text = async (url) => { const r = await fetch(url); if (!r.ok) throw new Error(tr("No se pudo leer {0}", url)); return r.text(); };

const sizeOf = (cache, keys) => keys.reduce((s, k) => s + k.length + JSON.stringify(cache[k]).length, 0);

/* Solo las tablas, columnas y medidas que usan los objetos que viajan. Nunca expresiones, consultas, roles ni relaciones. */
function slimModel(model, report, keys) {
  const cols = new Set(), names = new Set();
  const walk = (x) => {
    if (typeof x === "string") { names.add(x); return; }
    if (!x || typeof x !== "object") return;
    if (Array.isArray(x)) { if (x.length === 2 && typeof x[0] === "string" && typeof x[1] === "string") cols.add(x[0] + "\0" + x[1]); x.forEach(walk); return; }
    if (typeof x.table === "string" && typeof x.column === "string") cols.add(x.table + "\0" + x.column);
    Object.values(x).forEach(walk);
  };
  walk(report);
  for (const k of keys) walk(JSON.parse(k));
  const bare = ({ expression, dax, source, query, ...rest }) => rest;
  /* de los metadatos solo lo que dibuja: nunca descripciones, sinónimos, KPI ni otras expresiones */
  const only = (m) => Object.fromEntries(["fmt", "dtype", "nativeDataType", "cat", "sortby", "summarize", "binary", "hidden"].filter((k) => m?.[k] !== undefined).map((k) => [k, m[k]]));
  const pick = (o, keep) => Object.fromEntries(Object.entries(o || {}).filter(([k]) => keep(k)).map(([k, m]) => [k, only(m)]));
  const used = (t, c) => cols.has(t + "\0" + c);
  const tables = (model.tables || []).map((t) => ({ name: t.name, columns: (t.columns || []).filter((c) => used(t.name, c.name)).map(bare) })).filter((t) => t.columns.length);
  const measures = Array.isArray(model.measures) ? model.measures.filter((m) => names.has(m.name)).map(bare) : [];
  const colKey = (k) => { const m = /^(.*)\[(.*)\]$/.exec(k); return !!m && used(m[1], m[2]); };
  return { name: "", serial: model.serial, tables, measures, meta: { cols: pick(model.meta?.cols, colKey), measures: pick(model.meta?.measures, (k) => names.has(k)) } };
}

/* Qué filas viajan. En un archivo publicado no hay inicio de sesión: la seguridad por roles solo vale si se aplica ahora. */
function roleNotice(roles) {
  const defined = S.model?.meta?.roles || [];
  const active = roles?.length ? roles : S.viewAs?.roles || [], user = roles?.length ? "" : S.viewAs?.user || "";
  if (active.length || user) return tr("Solo se incluyen las filas que ve «{0}». Quien abra el archivo ve eso mismo, sin iniciar sesión.", [...active, user].filter(Boolean).join(", "));
  return defined.length ? tr("El modelo tiene roles de seguridad y no hay ninguno activo en «Ver como»: se incluyen TODAS las filas.") : "";
}

/* Imagen de lo que el visor no puede dibujar, tal como se ve ahora en la app. */
async function stills(report) {
  const wanted = report.pages.flatMap((p) => p.visuals.filter((v) => !v.hidden && !lib().LIVE.has(v.type) && !lib().PASSIVE.has(v.type)).map((v) => ({ v, p })));
  const out = {};
  if (!wanted.length) return { out, wanted };
  const cross = S.cross;
  S.cross = null;
  try {
    for (const page of await OBX.pagesToCanvas(1, false, true)) for (const { v } of wanted) {
      const b = page.boxes[v.id];
      if (!b) continue;
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(b.w)); c.height = Math.max(1, Math.round(b.h));
      c.getContext("2d").drawImage(page.canvas, b.x, b.y, b.w, b.h, 0, 0, c.width, c.height);
      out[v.id] = c.toDataURL("image/png");
    }
  } finally { S.cross = cross; renderCanvas(); }
  return { out, wanted };
}

async function openViewer(host) {
  const index = await text("/index.html");
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true"); frame.tabIndex = -1;
  frame.style.cssText = "position:fixed;left:-100000px;top:0;width:2000px;height:1300px;border:0";
  const ready = new Promise((ok, no) => {
    const timer = setTimeout(() => no(new Error(tr("El visor no respondió"))), 60000);
    host.ready = () => { clearTimeout(timer); ok(); };
    host.fail = (e) => { clearTimeout(timer); no(e); };
  });
  window.__VIVO_HOST__ = host;
  frame.srcdoc = lib().shell(index);
  document.body.append(frame);
  try { await ready; } catch (e) { frame.remove(); delete window.__VIVO_HOST__; throw e; }
  return { frame, close: () => { frame.remove(); delete window.__VIVO_HOST__; } };
}

/* Contorno de una marca, en píxeles del lienzo y recortado a su objeto visual. null = no se ve. */
function outline(el, canvas) {
  const visual = el.closest(".visual"), box = (visual.querySelector(".vb") || visual).getBoundingClientRect(), o = canvas.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  if (r.width <= 0 && r.height <= 0) return null;
  const x0 = Math.max(r.left, box.left), x1 = Math.min(r.right, box.right), y0 = Math.max(r.top, box.top), y1 = Math.min(r.bottom, box.bottom);
  if (x1 < x0 || y1 < y0) return null;
  if (el.tagName === "path" && el.getTotalLength) {
    const len = el.getTotalLength(), m = el.getScreenCTM();
    if (len && m) return { pts: Array.from({ length: 48 }, (_, i) => { const p = el.getPointAtLength((len * i) / 48).matrixTransform(m); return [p.x - o.left, p.y - o.top]; }), area: (x1 - x0) * (y1 - y0) };
  }
  // una marca diminuta (punto de una línea) se agranda para poder tocarla
  const gx = Math.max(0, 10 - (x1 - x0)) / 2, gy = Math.max(0, 10 - (y1 - y0)) / 2;
  const L = x0 - gx - o.left, R = x1 + gx - o.left, T = y0 - gy - o.top, B = y1 + gy - o.top;
  return { pts: [[L, T], [R, T], [R, B], [L, B]], rect: true, area: (R - L) * (B - T) };
}
function navLinks(canvas, page, pages) {
  const o = canvas.getBoundingClientRect(), out = [];
  const add = (el, target) => {
    const index = pages.findIndex((p) => p.id === target), r = el.getBoundingClientRect();
    if (index >= 0 && pages[index] !== page && r.width > 0 && r.height > 0) out.push({ page: index, x: r.left - o.left, y: r.top - o.top, w: r.width, h: r.height });
  };
  for (const el of canvas.querySelectorAll(".visual[data-id]")) {
    const v = page.visuals.find((x) => x.id === el.dataset.id);
    if (!v) continue;
    if (v.action?.type === "page" && v.action.enabled !== false && ["button", "shape", "image"].includes(v.type)) add(el, v.action.target);
    if (v.type === "navigator") for (const b of el.querySelectorAll(".nav-b[data-id]")) add(b, b.dataset.id);
  }
  return out;
}

/* Recorre páginas y selecciones. `shots`: además, una imagen de cada estado y las zonas que se pueden tocar. */
async function capture({ roles, limits, shots = false, live = false, onProgress, signal } = {}) {
  if (!S.model || !S.report?.pages?.length) throw new Error(tr("No hay ningún informe que exportar"));
  await flushReport();
  const avisos = [roleNotice(roles)].filter(Boolean);
  const report = lib().sanitizeReport(JSON.parse(JSON.stringify(S.report, REPORT_REPLACER)));
  if (!report.pages.length) throw new Error(tr("No hay ninguna página visible que exportar"));
  if (report.pages.length < S.report.pages.length) avisos.push(tr("Las páginas ocultas y las de información sobre herramientas no se incluyen."));
  const still = await stills({ pages: S.report.pages.filter(lib().shownPage) });
  for (const { v, p } of still.wanted) avisos.push(tr("«{0}» ({1}) se muestra como imagen: no filtra ni se filtra.", vname(v), p.name) + (still.out[v.id] ? "" : " " + tr("No se pudo dibujar.")));
  const data = { v: 1, lang: I18N.lang, locale: NUM_LOC, now: window.BINAM_NOW || new Date().toISOString(), model: JSON.parse(JSON.stringify(S.model)), report, cache: {}, still: still.out, states: [] };
  const host = { data, query: async (body) => {
    try { return await api("POST", "/api/query", consultaCompleta(roles?.length ? { ...body, as: roles } : body)); }
    // el mensaje del motor puede citar fórmulas, rutas o valores: no viaja
    catch { return { __error: tr("No se pudo calcular este dato") }; }
  } };
  const viewer = await openViewer(host);
  const pages = [];
  let bytes = 0, images = 0;
  const unlinked = new Set();
  try {
    const api_ = host.viewer, doc = viewer.frame.contentDocument, canvas = () => doc.getElementById("canvas");
    const report_ = host.data.report;
    const shot = async (page, found) => {
      const el = canvas(), w = parseFloat(el.style.width), hh = parseFloat(el.style.height);
      const hot = [];
      for (const t of found.list) for (const node of t.els) { const o = outline(node, el); if (o) hot.push({ ...o, id: api_.idOf(t) }); }
      hot.sort((a, b) => b.area - a.area); // las zonas pequeñas quedan encima
      // JPEG y como mucho ~2 megapíxeles: una página muy alta se ve pequeña en la diapositiva
      const png = await OBX.canvasImage(el, w, hh, Math.min(1.25, Math.sqrt(1.8e6 / (w * hh))), "image/jpeg", 0.78);
      images += png.length;
      return { png, w, h: hh, hot, links: navLinks(el, page, report_.pages) };
    };
    for (const [i, page] of report_.pages.entries()) {
      api_.used.clear();
      await api_.setPage(i);
      const found = await api_.targets();
      for (const id of found.skipped) avisos.push(tr("El segmentador «{0}» ({1}) es de intervalo, fecha o texto: se ve, pero no filtra.", vname(page.visuals.find((v) => v.id === id)), page.name));
      const size = { w: parseFloat(canvas().style.width), h: parseFloat(canvas().style.height) };
      const entry = { page, size, states: [], keys: new Set(api_.used), shot: shots ? await shot(page, found) : null };
      bytes += sizeOf(host.data.cache, [...entry.keys]);
      if (bytes > limits.bytes && !shots) throw new Error(tr("El informe es demasiado grande para guardarlo con datos vivos"));
      const todo = new Map();
      for (const t of found.list) { const id = api_.idOf(t); if (id) todo.set(id, t); }
      // lo que no tiene dónde tocarse en la imagen (lista cerrada, fila fuera de la vista): sin diapositiva
      const linkable = new Set(shots ? [...todo].filter(([, t]) => t.els.some((n) => outline(n, canvas()))).map(([id]) => id) : []);
      const left = report_.pages.length - i, maxStates = data.states.length + Math.ceil((limits.states - data.states.length) / left);
      const maxImages = shots ? images + (limits.images - images) / left : 0;
      let skipped = 0;
      // por turnos entre objetos visuales: si el cupo no llega, ninguno se queda sin nada
      const turn = new Map(), queue = [...todo].map(([id, t]) => { const n = turn.get(t.vid) || 0; turn.set(t.vid, n + 1); return [n, id, t]; }).sort((a, b) => a[0] - b[0]);
      for (const [, id, t] of queue) {
        const linked = linkable.has(id);
        if (shots && !linked) { unlinked.add(`${vname(page.visuals.find((v) => v.id === t.vid))} (${page.name})`); if (!live) continue; }
        if (signal?.aborted) throw new DOMException("abort", "AbortError");
        if (data.states.length >= maxStates || bytes >= limits.bytes || (shots && linked && images >= maxImages)) { skipped++; continue; }
        const before = new Set(Object.keys(host.data.cache));
        api_.used.clear();
        await api_.apply(t);
        const fresh = Object.keys(host.data.cache).filter((k) => !before.has(k)), add = sizeOf(host.data.cache, fresh);
        if (!(shots && !live) && bytes + add > limits.bytes) { for (const k of fresh) delete host.data.cache[k]; skipped++; continue; }
        bytes += add;
        data.states.push(id);
        for (const k of api_.used) entry.keys.add(k);
        entry.states.push({ id, label: labelOf(page, t), shot: shots && linked ? await shot(page, await api_.targets()) : null });
        onProgress?.(data.states.length);
      }
      if (skipped) avisos.push(tr("{0}: {1} selecciones quedan sin guardar por el límite de tamaño; al tocarlas no pasará nada.", page.name, skipped));
      await api_.reset();
      pages.push(entry);
    }
  } finally { viewer.close(); }
  if (unlinked.size) avisos.push(tr("Algunas selecciones no tienen zona donde tocar en la diapositiva (lista desplegable o fuera de la vista): {0}.", [...unlinked].join(", ")));
  data.cache = host.data.cache; data.report = host.data.report;
  data.model = slimModel(data.model, data.report, Object.keys(data.cache));
  const marked = new Set(S.model.sensitive || []);
  const sensitive = data.model.tables.flatMap((t) => t.columns.map((c) => `${t.name}[${c.name}]`)).filter((id) => marked.has(id.toLowerCase()));
  if (sensitive.length) avisos.unshift(tr("El informe usa columnas marcadas como sensibles y sus datos se incluyen: {0}", sensitive.join(", ")));
  return { data, pages, avisos, paginas: pages.length, estados: data.states.length };
}
function labelOf(page, t) {
  const v = page.visuals.find((x) => x.id === t.vid), value = t.kind === "x" ? t.val : t.val[1]?.h ? t.val[1].h.nodes[0].at(-1) : t.val[0][0];
  return `${vname(v)}: ${value == null ? tr("(En blanco)") : value}`;
}

/* ---------- sitio web estático ---------- */
/* Lo publicado va siempre cifrado: `sellar(password)` es la única forma de obtener los archivos. */
async function viewerFiles() {
  return Promise.all(lib().FILES.map(async (name) => ({ name, data: await text("/" + name) })));
}
async function sitio({ roles, onProgress, signal } = {}) {
  const f = await capture({ roles, limits: LIMITS.web, onProgress, signal });
  const fixed = [{ name: "index.html", data: lib().shell(await text("/index.html")) }, ...(await viewerFiles())];
  const datos = JSON.stringify(f.data);
  const size = (x) => new TextEncoder().encode(x).length;
  return {
    avisos: f.avisos, paginas: f.paginas, estados: f.estados,
    /* aproximado: el cifrado en base64 ocupa un tercio más */
    bytes: fixed.reduce((n, a) => n + size(a.data), Math.ceil(size(datos) / 3) * 4),
    sellar: async (password) => [...fixed, { name: "data.json", data: JSON.stringify(await CIFRADO.sellar(datos, password)) }],
  };
}

/* ---------- PowerPoint ---------- */
/* Datos del complemento de una diapositiva: solo su página. */
function pageData(data, entry) {
  return { ...data, report: { ...data.report, pages: [entry.page] }, states: entry.states.map((s) => s.id),
    cache: Object.fromEntries([...entry.keys].filter((k) => data.cache[k]).map((k) => [k, data.cache[k]])),
    still: Object.fromEntries(entry.page.visuals.filter((v) => data.still[v.id]).map((v) => [v.id, data.still[v.id]])) };
}
/* Una diapositiva visible por página y, detrás, una oculta por selección, enlazadas entre sí. */
function deck(f, live) {
  const slides = [], baseAt = [], at = new Map();
  for (const entry of f.pages) {
    baseAt.push(slides.length); slides.push({ entry, state: null });
    for (const state of entry.states) if (state.shot) { at.set(state.id, slides.length); slides.push({ entry, state }); }
  }
  return slides.map(({ entry, state }, i) => {
    const shot = (state || entry).shot, base = baseAt[f.pages.indexOf(entry)];
    const hot = shot.hot.flatMap(({ id, pts, rect }) => {
      const slide = id === null || (state && id === state.id) ? (state ? base : null) : at.get(id);
      return slide == null ? [] : [{ pts, rect, slide }];
    });
    const name = entry.page.name || "";
    return {
      png: shot.png, w: shot.w, h: shot.h, hot, links: shot.links.map((l) => ({ ...l, page: baseAt[l.page] })),
      hidden: !!state, clear: state ? base : undefined,
      alt: state ? `${name} · ${state.label}` : name,
      notes: [tr("Página: {0}", name), state ? tr("Selección: {0}", state.label) : tr("En presentación, toca un dato para filtrar; toca el fondo de una diapositiva filtrada para volver.")].join("\n"),
      addin: live && !state ? pageData(f.data, entry) : undefined,
    };
  });
}
/* Con contraseña, fuera del complemento no queda nada del informe: ni imágenes, ni nombres, ni notas, ni diapositivas ocultas. */
async function lockedImage({ w, h }) {
  const k = Math.min(1, 1280 / Math.max(w, h)), c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w * k)); c.height = Math.max(1, Math.round(h * k));
  const g = c.getContext("2d");
  g.fillStyle = "#f3f2f1"; g.fillRect(0, 0, c.width, c.height);
  g.fillStyle = "#323130"; g.textAlign = "center"; g.textBaseline = "middle";
  g.font = `${Math.max(10, Math.round(c.width / 38))}px "Segoe UI", sans-serif`;
  g.fillText(tr("Contenido protegido con contraseña."), c.width / 2, c.height / 2 - c.width / 40, c.width * 0.9);
  g.fillText(tr("Ábrelo con el complemento de Binam Data."), c.width / 2, c.height / 2 + c.width / 40, c.width * 0.9);
  return OBX.blobOf(c);
}
async function lockedDeck(f, password) {
  const slides = [];
  for (const [i, entry] of f.pages.entries()) {
    slides.push({
      png: await lockedImage(entry.size), ...entry.size, hot: [], links: [],
      alt: tr("Página {0}", i + 1),
      notes: [tr("Contenido protegido con contraseña."), tr("Ábrelo con el complemento de Binam Data.")].join("\n"),
      addin: await CIFRADO.sellar(JSON.stringify(pageData(f.data, entry)), password),
    });
  }
  return slides;
}
async function pptxVivo({ live = false, password = "", roles, onProgress, signal } = {}) {
  if (password && !live) throw new Error("Solo los datos vivos admiten contraseña.");
  const f = await capture({ roles, limits: live ? LIMITS.live : LIMITS.slides, shots: !password, live, onProgress, signal });
  const slides = password ? await lockedDeck(f, password) : deck(f, live);
  const ok = await OBX.saveBin(OBX.safeName(S.report.title || $("#projname").value) + ".pptx",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation", await OBX.pptx(slides, OBX.zipSmall), !!password);
  return { ok, avisos: f.avisos, paginas: f.paginas, estados: f.estados };
}

/* ---------- Exportar > PowerPoint ---------- */
const MODES = [
  ["static", "Imágenes estáticas", "Una diapositiva por página, como imagen."],
  ["click", "Interactivo en cualquier programa", "Diapositivas ocultas y zonas sobre cada dato. En presentación, al tocar un dato se ve el informe filtrado. Sin complementos ni conexión; una selección a la vez."],
  ["live", "Datos vivos (PowerPoint)", "Complemento que filtra dentro de la diapositiva. Necesita conexión y tener instalado el complemento de Binam Data; si no, funciona como el modo anterior."],
];
function dialog() {
  document.querySelectorAll(".mdl-modal").forEach((x) => x.remove());
  const abort = new AbortController();
  const password = CIFRADO.campos();
  const close = () => { abort.abort(); password.limpiarManual(); m.remove(); };
  const note = h("p", { class: "muted", id: "pp-note", hidden: true }, tr("El archivo llevará dentro los datos de todas las selecciones, incluidas las filas de las tablas: quien lo tenga puede leerlos."),
    roleNotice() ? " " + roleNotice() : "");
  const lock = h("input", { type: "checkbox", id: "pp-cifrar" });
  const plain = h("p", { class: "muted", id: "pp-legible" }, tr("Sin contraseña, los datos viajan legibles dentro del archivo."));
  const locked = h("p", { class: "muted", id: "pp-protegido" }, tr("Los datos van cifrados y no se incluyen imágenes del informe: sin el complemento solo se ve un aviso."));
  const protect = h("div", { id: "pp-proteger", hidden: true }, h("label", {}, lock, " ", tr("Proteger con contraseña")), plain, locked, password.nodo);
  let mode = "static";
  const refresh = () => {
    note.hidden = mode === "static" || (mode === "live" && lock.checked);
    protect.hidden = mode !== "live";
    plain.hidden = lock.checked;
    locked.hidden = password.nodo.hidden = !lock.checked;
  };
  lock.onchange = refresh;
  refresh();
  // «Datos vivos» no se ofrece: sin el complemento, PowerPoint web muestra la diapositiva en blanco. Solo lo activan las pruebas.
  const radios = MODES.filter(([key]) => key !== "live" || window.BINAM_DATOS_VIVOS).map(([key, title, help]) => h("label", { style: "display:block;margin:8px 0" },
    h("input", { type: "radio", name: "pp-mode", id: "pp-" + key, value: key, checked: key === "static", onchange: () => { mode = key; refresh(); } }),
    " ", h("b", {}, tr(title)), h("span", { class: "muted", style: "display:block;margin-left:22px" }, tr(help))));
  const progress = h("p", { id: "pp-prog", role: "status" }), list = h("ul", { id: "pp-warn" });
  const ok = h("button", { class: "primary", id: "pp-ok" }, tr("Exportar"));
  const cancel = h("button", { id: "pp-cancel", onclick: close }, tr("Cancelar"));
  const m = h("div", { class: "mdl-modal", role: "dialog", "aria-modal": "true", "aria-label": tr("Exportar a PowerPoint"), "data-dlg": "pptx" },
    h("div", { class: "md-box", style: "max-width:520px" },
      h("div", { class: "md-h" }, h("b", {}, tr("Exportar a PowerPoint")), h("button", { class: "md-x", "aria-label": tr("Cerrar"), onclick: close }, "✕")),
      h("div", { class: "md-b" }, radios, protect, note, progress, list),
      h("div", { class: "md-f" }, h("span", { class: "sp" }), ok, cancel)));
  ok.onclick = async () => {
    if (mode === "static") { close(); return OBX.exportPptx().catch((e) => toast(e.message, true)); }
    let secret = "";
    if (mode === "live" && lock.checked) {
      try { secret = password.clave(); } catch (e) { progress.textContent = e.message; return; }
    }
    const inputs = [...radios.map((r) => r.querySelector("input")), lock];
    ok.disabled = true; inputs.forEach((x) => { x.disabled = true; });
    progress.textContent = tr("Preparando PowerPoint…");
    try {
      const r = await pptxVivo({ live: mode === "live", password: secret, signal: abort.signal, onProgress: (n) => { progress.textContent = tr("Calculando selecciones: {0}", n); } });
      password.limpiarManual();
      progress.textContent = tr("Listo: {0} página(s) y {1} selección(es).", r.paginas, r.estados);
      list.replaceChildren(...r.avisos.map((a) => h("li", {}, a)));
      ok.remove(); cancel.textContent = tr("Cerrar");
    } catch (e) {
      if (e.name === "AbortError") return;
      progress.textContent = e.message; ok.disabled = false; inputs.forEach((x) => { x.disabled = false; });
    }
  };
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") close(); });
  document.body.append(m);
  ok.focus();
  return true;
}

window.VIVO = { LIMITS, capture, sitio, pptxVivo, deck, slimModel, dialog };
ACT.pptx = dialog;
})();
