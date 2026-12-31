/* Binam Data export formats (own code, no libraries): CSV, Excel .xlsx, PNG (page / visual), PowerPoint .pptx, model BIM/TMDL.
   Loaded after chrome.js. Everything is inside one scope; the only global is window.OBX (used by interact.js and the tests).
   Zip: "store" method only (no compression) with CRC-32, UTF-8 names; enough for OOXML (.xlsx/.pptx) and the TMDL zip. */
(() => {
const enc = new TextEncoder();
const NATV = () => window.__BINAM_NATIVE__;

/* ---------- zip (store) ---------- */
const CRC = (() => { const t = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } return t; })();
const crc32 = (b) => { let c = 0xffffffff; for (let i = 0; i < b.length; i++) c = CRC[(c ^ b[i]) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
function zip(files) { // files: [{ name, data: string | Uint8Array }]
  const parts = [], cen = []; let off = 0;
  const u16 = (v, n) => v.push(n & 255, (n >> 8) & 255), u32 = (v, n) => { u16(v, n & 0xffff); u16(v, (n >>> 16) & 0xffff); };
  for (const f of files) {
    // normalmente «store»; zipSmall entrega partes ya comprimidas (method 8, con su crc y tamaño originales)
    const nm = enc.encode(f.name), d = typeof f.data === "string" ? enc.encode(f.data) : f.data, crc = f.method ? f.crc : crc32(d), method = f.method || 0, size = f.method ? f.size : d.length, lh = [];
    u32(lh, 0x04034b50); u16(lh, 20); u16(lh, 0x0800); u16(lh, method); u16(lh, 0); u16(lh, 0x21); u32(lh, crc); u32(lh, d.length); u32(lh, size); u16(lh, nm.length); u16(lh, 0);
    parts.push(new Uint8Array(lh), nm, d);
    const ch = []; u32(ch, 0x02014b50); u16(ch, 20); u16(ch, 20); u16(ch, 0x0800); u16(ch, method); u16(ch, 0); u16(ch, 0x21); u32(ch, crc); u32(ch, d.length); u32(ch, size); u16(ch, nm.length); u16(ch, 0); u16(ch, 0); u16(ch, 0); u16(ch, 0); u32(ch, 0); u32(ch, off);
    cen.push(new Uint8Array(ch), nm);
    off += lh.length + nm.length + d.length;
  }
  const csz = cen.reduce((s, x) => s + x.length, 0), end = [];
  u32(end, 0x06054b50); u16(end, 0); u16(end, 0); u16(end, files.length); u16(end, files.length); u32(end, csz); u32(end, off); u16(end, 0);
  const all = [...parts, ...cen, new Uint8Array(end)], out = new Uint8Array(off + csz + end.length); let p = 0;
  for (const x of all) { out.set(x, p); p += x.length; }
  return out;
}

/* zip con el XML comprimido: miles de zonas de PowerPoint ocupan diez veces menos */
async function zipSmall(files) {
  return zip(await Promise.all(files.map(async (f) => {
    if (!/\.(xml|rels)$/.test(f.name)) return f;
    const d = typeof f.data === "string" ? enc.encode(f.data) : f.data;
    const packed = new Response(new Blob([d]).stream().pipeThrough(new CompressionStream("deflate-raw")));
    return { name: f.name, method: 8, crc: crc32(d), size: d.length, data: new Uint8Array(await packed.arrayBuffer()) };
  })));
}

/* ---------- saving ---------- */
const hex = (u8) => { let s = ""; for (let i = 0; i < u8.length; i++) s += (u8[i] < 16 ? "0" : "") + u8[i].toString(16); return s; };
async function saveBin(name, mime, u8, cifrado = false) {
  if (!cifrado && !await PROT.exportar()) return false;
  if (NATV()) { const r = await NATV().call("save", { name, hex: hex(u8) }); if (r) toast(tr("Guardado: ") + r.path); return !!r; }
  const a = h("a", { href: URL.createObjectURL(new Blob([u8], { type: mime })), download: name });
  document.body.append(a); a.click(); a.remove(); return true;
}
function xdlg(title, body, foot) { // same markup as chrome.js (its dlg is private to that file)
  document.querySelectorAll(".mdl-modal").forEach((x) => x.remove());
  const m = h("div", { class: "mdl-modal", role: "dialog", "aria-modal": "true", "aria-label": title },
    h("div", { class: "md-box" }, h("div", { class: "md-h" }, h("b", {}, title), h("button", { class: "md-x", "aria-label": tr("Cerrar"), onclick: () => m.remove() }, "✕")), h("div", { class: "md-b" }, body), h("div", { class: "md-f" }, foot)));
  m.addEventListener("keydown", (e) => { if (e.key === "Escape") m.remove(); });
  document.body.append(m); (m.querySelector("select,button.primary") || m).focus?.();
  return m;
}
const safeName = (s, d = "Informe") => (String(s || "").replace(/[^\w\- áéíóúñÁÉÍÓÚÑ]/g, "").trim() || d);

/* ---------- data: CSV and xlsx ---------- */
const csvCell = (x) => { const s = x == null ? "" : String(x); return /[",\r\n]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s; };
const csvText = (cols, rows) => "﻿" + [cols, ...rows].map((r) => r.map(csvCell).join(",") + "\r\n").join(""); // UTF-8 con BOM, CRLF tambien tras la ultima linea (medido en Desktop)
const esc = (s) => String(s).replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/g, "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const colL = (i) => { let s = ""; for (i++; i > 0; i = Math.floor((i - 1) / 26)) s = String.fromCharCode(65 + ((i - 1) % 26)) + s; return s; };
const XH = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
function xlsx(cols, rows, sheet = "Datos") {
  const nm = esc(String(sheet).replace(/[\[\]:*?\/\\]/g, " ").slice(0, 31) || "Datos");
  const cell = (v, r, c, st) => {
    const ref = colL(c) + r, s = st ? ` s="1"` : "";
    if (v == null || v === "") return "";
    if (typeof v === "number" && isFinite(v)) return `<c r="${ref}"${s}><v>${v}</v></c>`;
    if (typeof v === "boolean") return `<c r="${ref}" t="b"${s}><v>${v ? 1 : 0}</v></c>`;
    return `<c r="${ref}" t="inlineStr"${s}><is><t xml:space="preserve">${esc(v)}</t></is></c>`;
  };
  const sd = [cols, ...rows].map((row, i) => `<row r="${i + 1}">${row.map((v, c) => cell(v, i + 1, c, i === 0)).join("")}</row>`).join("");
  const dim = `A1:${colL(Math.max(cols.length, 1) - 1)}${rows.length + 1}`;
  return zip([
    { name: "[Content_Types].xml", data: XH + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>' },
    { name: "_rels/.rels", data: XH + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>' },
    { name: "xl/workbook.xml", data: XH + `<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="${nm}" sheetId="1" r:id="rId1"/></sheets></workbook>` },
    { name: "xl/_rels/workbook.xml.rels", data: XH + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>' },
    { name: "xl/styles.xml", data: XH + '<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>' },
    { name: "xl/worksheets/sheet1.xml", data: XH + `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="${dim}"/><sheetData>${sd}</sheetData></worksheet>` },
  ]);
}

const LIMIT = 150000; // extension propia (xlsx/subyacentes): filas por exportacion
const DESK_LINES = 30000; // medido en Desktop 2.160 (notes/41 A): 30 000 lineas del CSV, cabecera incluida
/* combinado con leyenda: el lienzo pide las columnas en otra consulta (por serie); el archivo junta las dos como se dibujan,
   y el valor de línea (de la categoría) se repite en cada serie */
async function comboData(v, q, base, s) {
  const bars = await api("POST", "/api/query", consultaCompleta({ ...q, groups: [...q.groups, [s.table, s.column]], measures: specOf(v.fields.values.slice(0, 1)), order: undefined, limit: 0 }));
  const n = q.groups.length, rest = n + Math.min(v.fields.values.length, 8), bySeries = new Map();
  for (const row of bars.rows) { const k = JSON.stringify(row.slice(0, n)); if (!bySeries.has(k)) bySeries.set(k, []); bySeries.get(k).push(row.slice(n)); }
  return {
    columns: [...base.columns.slice(0, n), ...bars.columns.slice(n), ...base.columns.slice(rest)],
    rows: base.rows.flatMap((row) => (bySeries.get(JSON.stringify(row.slice(0, n))) || [[null, null]]).map((x) => [...row.slice(0, n), ...x, ...row.slice(rest)])),
  };
}
async function dataFor(v, underlying, limit = LIMIT) {
  if (!underlying) {
    const q = { ...queryFor(v), limit }, s = v.fields.series?.[0];
    const r = await api("POST", "/api/query", consultaCompleta(q));
    if (s && dualAxis(v) && v.fields.values.length) return comboData(v, q, r, s);
    return { columns: r.columns, rows: r.rows };
  }
  const f = v.fields || {}, any = Object.values(f).flat().find((x) => x && x.table && S.model.tables.some((t) => t.name === x.table));
  const t = any && S.model.tables.find((x) => x.name === any.table);
  if (!t) throw new Error(tr("Este objeto visual no tiene una tabla con datos subyacentes"));
  const q = { groups: t.columns.map((c) => [t.name, c.name]), measures: [], filters: filtersFor(v), limit };
  const r = await api("POST", "/api/query", consultaCompleta(q));
  return { columns: r.columns, rows: r.rows, table: t.name };
}
async function exportData(v, opt = {}) { // extension propia de Binam Data: .xlsx y datos subyacentes (Desktop solo exporta CSV resumido)
  const d = await dataFor(v, !!opt.underlying), base = safeName(((window.fo && fo(v, "title", "text")) || v.type) + (opt.underlying ? " (datos subyacentes)" : ""), "Datos");
  if (opt.format === "csv") return saveFile(base + ".csv", "text/csv", csvText(d.columns, d.rows));
  return saveBin(base + ".xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", xlsx(d.columns, d.rows, (window.fo && fo(v, "title", "text")) || v.type));
}
function limitWarning() { // aviso medido en Desktop: «Los datos exceden el límite» con Continuar / Cancelar
  return new Promise((ok) => {
    let done = false; const end = (r) => { if (!done) { done = true; ok(r); } };
    const m = xdlg(tr("Los datos exceden el límite"), [h("p", {}, tr("Sus datos son demasiado grandes. Puede producirse algún muestreo de datos."))], []);
    m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "ex-cont", onclick: () => { m.remove(); end(true); } }, "Continuar"), h("button", { id: "ex-cancel", onclick: () => { m.remove(); end(false); } }, tr("Cancelar")));
    new MutationObserver((_, o) => { if (!m.isConnected) { o.disconnect(); end(false); } }).observe(document.body, { childList: true });
  });
}
const deskName = (v) => { const a = autoTitle(v); return safeName(vtitle(v) || [a.title, a.by].filter(Boolean).join(" "), "data") + ".csv"; }; // el título del visual; sin título, data.csv (medido, notes/68 R86)
async function exportDesktop(v) { // Exportar datos como Desktop: sin dialogo previo, CSV UTF-8 con BOM, valores crudos, sin totales, tope de 30 000 lineas
  try {
    const d = await dataFor(v, false, DESK_LINES);
    let rows = d.rows;
    if (rows.length > DESK_LINES - 1) { if (!(await limitWarning())) return false; rows = rows.slice(0, DESK_LINES - 1); }
    // en un gráfico importado Desktop escribe los valores antes que la categoría (medido en columnas agrupadas, notes/68 R86)
    const g = v.pbi?.visualType && CARTESIAN.has(v.type) ? queryFor(v).groups.length : 0, turn = (row) => (g ? [...row.slice(g), ...row.slice(0, g)] : row);
    const ok = await saveFile(deskName(v), "text/csv", csvText(turn(d.columns), rows.map(turn)));
    if (ok && !NATV()) toast(tr("Datos exportados"));
    return ok;
  } catch (e) { toast(e.message, true); return false; }
}
function exportDialog(v) { return exportDesktop(v); }
function exportDialogExt(v) { // extension propia de Binam Data (sin equivalente en Desktop): datos resumidos/subyacentes y .xlsx
  const sel = (id, opts) => h("select", { id, style: "width:100%" }, opts.map(([k, t]) => h("option", { value: k }, t)));
  const what = sel("ex-what", [["sum", "Datos resumidos"], ["sub", "Datos subyacentes"]]), fmt = sel("ex-fmt", [["xlsx", "Libro de Excel (.xlsx)"], ["csv", "Valores separados por comas (.csv)"]]);
  const m = xdlg(tr("Exportar datos (extensión de Binam Data)"), [h("p", {}, tr("Selecciona los datos y el formato de exportación.")), h("label", {}, tr("Datos")), what, h("label", {}, tr("Formato de archivo")), fmt,
    h("p", { class: "muted", id: "ex-note" }, tr("Datos subyacentes: filas distintas de la tabla del primer campo con los filtros actuales. Límite: 150 000 filas."))], []);
  m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { class: "primary", id: "ex-ok", onclick: async () => { try { m.remove(); if (await exportData(v, { underlying: what.value === "sub", format: fmt.value }) && !NATV()) toast(tr("Datos exportados")); } catch (e) { toast(e.message, true); } } }, tr("Exportar")), h("button", { onclick: () => m.remove() }, tr("Cancelar")));
  return m;
}

/* ---------- PNG: render the page DOM through an SVG foreignObject ---------- */
function exportStyles(doc = document) {
  return [...doc.styleSheets].flatMap((sheet) => {
    if (sheet.disabled || (sheet.media.mediaText && !doc.defaultView.matchMedia(sheet.media.mediaText).matches)) return [];
    try { return [...sheet.cssRules].map((rule) => rule.cssText); }
    catch (e) { if (e.name !== "SecurityError") throw e; return []; }
  }).join("\n").replace(/&/g, "&amp;").replace(/</g, "&lt;");
}
const loadImg = (src) => new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = () => no(new Error(tr("No se pudo dibujar la página"))); i.src = src; });
const pxOf = (el, k) => parseFloat(el.style[k]) || 0;
function pdfClip(el, page, bounds) {
  const clip = { left: bounds.left, top: bounds.top, right: bounds.right, bottom: bounds.bottom };
  for (; el && el !== page; el = el.parentElement) {
    const style = getComputedStyle(el);
    if (style.visibility !== "visible" || style.opacity === "0") return null;
    if (style.overflowX === "visible" && style.overflowY === "visible") continue;
    const r = el.getBoundingClientRect();
    const left = r.left + (el.clientLeft || 0), top = r.top + (el.clientTop || 0);
    if (style.overflowX !== "visible") {
      clip.left = Math.max(clip.left, left);
      clip.right = Math.min(clip.right, left + (el instanceof SVGElement ? r.width : el.clientWidth));
    }
    if (style.overflowY !== "visible") {
      clip.top = Math.max(clip.top, top);
      clip.bottom = Math.min(clip.bottom, top + (el instanceof SVGElement ? r.height : el.clientHeight));
    }
  }
  return clip;
}
function preparePdfPage(page) {
  const bounds = page.getBoundingClientRect();
  for (const table of page.querySelectorAll(".visual table")) {
    const clip = pdfClip(table.parentElement, page, bounds);
    if (!clip) continue;
    const footer = table.tFoot;
    // Los pies usan celdas sticky y pueden tapar la última fila aunque quepa en el contenedor.
    const footTop = footer?.querySelector("td,th")?.getBoundingClientRect().top ?? clip.bottom;
    const rows = [...table.rows].map((row) => {
      const isFooter = row.parentElement === footer;
      const r = (isFooter ? row.cells[0] || row : row).getBoundingClientRect();
      const bottom = isFooter ? clip.bottom : Math.min(footTop, clip.bottom);
      return [row, r.top < clip.top - 0.5 || r.bottom > bottom + 0.5];
    });
    for (const [row, hide] of rows) if (hide) row.style.visibility = "collapse";
  }
  const text = [];
  const nodes = document.createTreeWalker(page, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  function add(value, rect, clip) {
    const bottom = Math.min(rect.bottom, clip.bottom);
    if (value.trim()) text.push({ value, x: rect.left - bounds.left, y: bottom - bounds.top,
      w: rect.right - rect.left, h: bottom - Math.max(rect.top, clip.top) });
  }
  for (let node; (node = nodes.nextNode());) {
    const el = node.parentElement, value = node.data.trim();
    if (!value || el.closest("title,desc,defs,style,script")) continue;
    const start = node.data.indexOf(value);
    range.setStart(node, start); range.setEnd(node, start + value.length);
    const boxes = range.getClientRects();
    if (!boxes.length) continue;
    const clip = pdfClip(el, page, bounds);
    if (!clip) continue;
    // La caja tipográfica puede sobresalir del renglón aunque se vea el texto.
    const fits = (r) => r.width > 0 && r.height > 0 && r.left >= clip.left - 0.5 && r.right <= clip.right + 0.5
      && Math.min(r.bottom, clip.bottom) - Math.max(r.top, clip.top) >= r.height / 2;
    if (boxes.length === 1 && fits(boxes[0])) {
      add(value.replace(/[ \t\r\n\f]+/g, " "), boxes[0], clip);
      continue;
    }
    let part = "", line, offset = start;
    for (const ch of value) {
      range.setStart(node, offset); offset += ch.length; range.setEnd(node, offset);
      const r = range.getBoundingClientRect(), visible = fits(r);
      if (line && (!visible || Math.abs(line.top - r.top) > 1)) {
        add(part, line, clip); part = ""; line = null;
      }
      if (!visible) continue;
      if (!line) line = { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
      line.left = Math.min(line.left, r.left); line.right = Math.max(line.right, r.right);
      part += ch;
    }
    if (line) add(part.trim(), line, clip);
  }
  return text;
}
function exportLinks(links, count) {
  const out = [];
  for (const { x, y, w, h, page, url } of links || []) {
    if (![x, y, w, h].every(Number.isFinite) || w <= 0 || h <= 0) continue;
    if (url !== undefined) {
      const target = webUrl(url);
      if (!target || target.length > 8192) continue;
      const parsed = new URL(target);
      if (parsed.username || parsed.password) continue;
      out.push({ x, y, w, h, url: parsed.href });
    } else if (Number.isInteger(page) && page >= 0 && page < count) {
      out.push({ x, y, w, h, page });
    }
  }
  return out;
}
function pageLinks(canvas, pageIndex) {
  const bounds = canvas.getBoundingClientRect(), links = [];
  const pages = S.report.pages, current = pages[pageIndex];
  const visuals = new Map(current.visuals.map((v) => [v.id, v]));
  function add(el, action) {
    if (!action || action.enabled === false) return;
    let target;
    if (action.type === "page") {
      const index = pages.findIndex((p) => p.id === action.target);
      if (index < 0 || index === pageIndex) return;
      target = { page: index };
    } else if (action.type === "url") {
      const url = webUrl(action.target);
      if (!url) return;
      target = { url };
    } else return;
    const clip = pdfClip(el.parentElement, canvas, bounds);
    if (!clip || getComputedStyle(el).visibility !== "visible" || getComputedStyle(el).opacity === "0") return;
    const r = el.getBoundingClientRect();
    const left = Math.max(r.left, clip.left), top = Math.max(r.top, clip.top);
    const w = Math.min(r.right, clip.right) - left, h = Math.min(r.bottom, clip.bottom) - top;
    if (w > 0 && h > 0) links.push({ ...target, x: left - bounds.left, y: top - bounds.top, w, h });
  }
  for (const el of canvas.querySelectorAll(".visual[data-id]")) {
    const v = visuals.get(el.dataset.id);
    if (!v) continue;
    if (["button", "shape", "image", "navigator"].includes(v.type)) add(el, v.action);
    if (v.type === "navigator" && (v.nav?.kind || "pages") === "pages") {
      for (const button of el.querySelectorAll(".nav-b[data-id]")) add(button, { type: "page", target: button.dataset.id });
    }
  }
  return links;
}
async function raster(cl, w, hh, scale, style, bf) {
  const xml = new XMLSerializer().serializeToString(cl);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${hh}"><foreignObject x="0" y="0" width="${w}" height="${hh}"><div xmlns="http://www.w3.org/1999/xhtml" style="width:${w}px;height:${hh}px;background:#fff;font-family:${bf.replace(/"/g, "'")}"><style>${style}</style>${xml}</div></foreignObject></svg>`;
  const img = await loadImg("data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg)), c = document.createElement("canvas");
  c.width = Math.round(w * scale); c.height = Math.round(hh * scale);
  const g = c.getContext("2d"); g.fillStyle = "#fff"; g.fillRect(0, 0, c.width, c.height); g.drawImage(img, 0, 0, c.width, c.height);
  return c;
}
/* Imagen del lienzo `el`, que puede estar en otro documento del mismo origen (marco de captura de datos vivos) */
async function canvasImage(el, w, hh, scale = 1, type = "image/png", quality = 0.95) {
  const doc = el.ownerDocument, cl = el.cloneNode(true);
  cl.removeAttribute("id"); cl.classList.remove("grid", "mobile"); cl.classList.add("export-canvas", "pdf-export");
  Object.assign(cl.style, { width: `${w}px`, height: `${hh}px`, transform: "none", position: "relative", left: "0px", top: "0px" });
  cl.querySelectorAll(".grip,.rh,.vicons,.vtools,.vint").forEach((x) => x.remove()); // .vh se queda: ocupa alto y las zonas se miden con ella
  return blobOf(await raster(cl, w, hh, scale, exportStyles(doc), doc.defaultView.getComputedStyle(doc.body).fontFamily), type, quality);
}
async function pagesToCanvas(scale = 1, pdf = false, ppt = false) {
  const n = await M5pdf(), root = document.getElementById("printroot"), out = [];
  try {
    if (pdf || ppt) {
      root.classList.add("pdf-export");
      Object.assign(root.style, { display: "block", position: "fixed", left: "-100000px", top: "0", pointerEvents: "none" });
      root.inert = true;
    }
    const style = exportStyles();
    const bf = getComputedStyle(document.body).fontFamily;
    for (const [i, sec] of [...root.children].entries()) {
      const cl = sec.firstElementChild, w = pxOf(cl, "width") || PAGE_W, hh = pxOf(cl, "height") || PAGE_MIN_H, boxes = {};
      if (pdf || ppt) cl.classList.add("pdf-export");
      // la etiqueta de confidencialidad viaja dentro de la imagen de cada página
      if (S.report.sensitivity) cl.append(h("div", { class: "export-sens", style: "position:absolute;right:8px;bottom:6px;font:12px 'Segoe UI',sans-serif;color:#323130;background:#fff;border:1px solid #c8c6c4;padding:1px 6px;z-index:99999" }, tr("Confidencialidad: {0}", tr(S.report.sensitivity))));
      const links = pdf || ppt ? pageLinks(cl, i) : [];
      const text = pdf ? preparePdfPage(cl) : [];
      cl.querySelectorAll(".visual[data-id]").forEach((e) => { boxes[e.dataset.id] = { x: pxOf(e, "left"), y: pxOf(e, "top"), w: pxOf(e, "width"), h: pxOf(e, "height") }; });
      const c = await raster(cl, w, hh, scale, style, bf);
      out.push({ name: sec.dataset.page, w, h: hh, canvas: c, boxes, scale, text, links });
    }
  } finally { M5.endPdf(); }
  if (out.length !== n) throw new Error(tr("No se pudieron dibujar todas las páginas"));
  return out;
}
const M5pdf = () => M5.pdf({ noPrint: true });
const blobOf = (c, type = "image/png", quality = 0.95) => new Promise((ok) => c.toBlob(async (b) => ok(new Uint8Array(await b.arrayBuffer())), type, quality));
async function pagePng(pi = null, scale = 1) { // PNG bytes of every page (or only page index `pi`)
  const pages = await pagesToCanvas(scale), res = [];
  for (let i = 0; i < pages.length; i++) if (pi == null || pi === i) res.push({ name: pages[i].name, bytes: await blobOf(pages[i].canvas), w: pages[i].canvas.width, h: pages[i].canvas.height });
  return res;
}
async function visualPng(v, scale = 1) {
  const pages = await pagesToCanvas(scale);
  for (const p of pages) {
    const b = p.boxes[v.id]; if (!b) continue;
    const c = document.createElement("canvas"); c.width = Math.max(1, Math.round(b.w * scale)); c.height = Math.max(1, Math.round(b.h * scale));
    c.getContext("2d").drawImage(p.canvas, b.x * scale, b.y * scale, b.w * scale, b.h * scale, 0, 0, c.width, c.height);
    return { bytes: await blobOf(c), w: c.width, h: c.height };
  }
  throw new Error(tr("No se encontró el objeto visual en el informe"));
}
async function exportPng(opt = {}) {
  toast(tr("Preparando las imágenes…"));
  const base = safeName(S.report.title || $("#projname").value);
  if (opt.visual) { const r = await visualPng(opt.visual, 1); return saveBin(safeName((window.fo && fo(opt.visual, "title", "text")) || opt.visual.type) + ".png", "image/png", r.bytes); }
  const pgs = await pagePng(opt.all ? null : S.page, 1);
  if (pgs.length === 1) return saveBin(base + (opt.all ? "" : " - " + safeName(pgs[0].name, "Página")) + ".png", "image/png", pgs[0].bytes);
  return saveBin(base + " (PNG).zip", "application/zip", zip(pgs.map((p, i) => ({ name: `${String(i + 1).padStart(2, "0")} ${safeName(p.name, "Página")}.png`, data: p.bytes }))));
}

/* ---------- PDF: una página por hoja, como imagen y con su tamaño (sin pasar por el cuadro de impresión, R70) ---------- */
const pdfHex = (n, digits) => n.toString(16).padStart(digits, "0");
function pdfFonts(pages, obj) {
  const codes = new Map();
  for (const { text } of pages) for (const { value } of text) for (const ch of value) {
    if (!codes.has(ch)) codes.set(ch, codes.size);
  }
  if (!codes.size) return { resources: "", codes };
  // Una fuente Type 3 sin marcas usa el mismo glifo vacío para todos los
  // caracteres. ToUnicode conserva el texto, incluso fuera de WinAnsi.
  obj(3, "", enc.encode("600 0 d0"));
  const chars = [...codes.keys()], fonts = [];
  for (let i = 0; i < chars.length; i += 255) {
    const chunk = chars.slice(i, i + 255), font = 4 + fonts.length * 2;
    fonts.push(`/F${fonts.length} ${font} 0 R`);
    const entries = chunk.map((ch, j) => {
      const utf16 = ch.split("").map((c) => pdfHex(c.charCodeAt(0), 4)).join("");
      return `<${pdfHex(j + 1, 2)}> <${utf16}>`;
    });
    const cmap = ["/CIDInit /ProcSet findresource begin", "12 dict begin begincmap",
      "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def",
      "/CMapName /BinamText def /CMapType 2 def",
      "1 begincodespacerange <01> <ff> endcodespacerange"];
    for (let j = 0; j < entries.length; j += 100) {
      const batch = entries.slice(j, j + 100);
      cmap.push(`${batch.length} beginbfchar`, ...batch, "endbfchar");
    }
    cmap.push("endcmap CMapName currentdict /CMap defineresource pop end end");
    const glyphs = chunk.map((_, j) => `/c${j}`);
    obj(font, `/Type/Font/Subtype/Type3/FontBBox[0 -200 600 800]/FontMatrix[.001 0 0 .001 0 0]`
      + `/CharProcs<<${glyphs.map((g) => g + " 3 0 R").join(" ")}>>`
      + `/Encoding<</Type/Encoding/Differences[1 ${glyphs.join(" ")}]>>`
      + `/FirstChar 1/LastChar ${chunk.length}/Widths[${chunk.map(() => 600).join(" ")}]/Resources<<>>/ToUnicode ${font + 1} 0 R`);
    obj(font + 1, "", enc.encode(cmap.join("\n")));
  }
  return { resources: `/Font<<${fonts.join(" ")}>>`, codes };
}
function pdfText(text, codes, height, scale, margin) {
  const num = (x) => x.toFixed(3);
  return text.map(({ value, x, y, w, h }) => {
    const chars = [...value], size = h * scale, baseline = height + margin - y * scale + size * 0.2;
    let font = -1, run = "";
    const ops = [`BT 3 Tr ${num(100 * w * scale / (chars.length * size * 0.6))} Tz 1 0 0 1 ${num(x * scale)} ${num(baseline)} Tm`];
    for (const ch of chars) {
      const code = codes.get(ch), next = Math.floor(code / 255);
      if (font !== next) {
        if (run) ops.push(`<${run}> Tj`);
        ops.push(`/F${next} ${num(size)} Tf`);
        font = next; run = "";
      }
      run += pdfHex(code % 255 + 1, 2);
    }
    ops.push(`<${run}> Tj ET`);
    return ops.join(" ");
  }).join("\n");
}
function pdfFile(pages) {
  const enc = new TextEncoder(), parts = [], at = [];
  let len = 0;
  const put = (x) => { const u = typeof x === "string" ? enc.encode(x) : x; parts.push(u); len += u.length; };
  const obj = (n, dict, data) => { at[n] = len; put(`${n} 0 obj\n<<${dict}${data ? `/Length ${data.length}` : ""}>>\n`); if (data) { put("stream\n"); put(data); put("\nendstream\n"); } put("endobj\n"); };
  put("%PDF-1.4\n");
  obj(1, "/Type/Catalog/Pages 2 0 R");
  const { resources, codes } = pdfFonts(pages, obj), firstPage = Math.max(3, at.length);
  obj(2, `/Type/Pages/Count ${pages.length}/Kids[${pages.map((_, i) => `${firstPage + i * 3} 0 R`).join(" ")}]`);
  let nextLink = firstPage + pages.length * 3;
  pages.forEach((p, i) => {
    // Desktop mide 2880 pt para un lienzo de 1920 px, con unos 7,5 pt por borde vertical.
    const scale = 1.5, margin = 7.5;
    const n = firstPage + i * 3, w = p.w * scale, h = p.h * scale;
    const annots = exportLinks(p.links, pages.length).map(({ x, y, w, h: height, page, url }) => {
      const rect = [x * scale, h + margin - (y + height) * scale, (x + w) * scale, h + margin - y * scale];
      const dest = url
        ? `/A<</S/URI/URI<${Array.from(enc.encode(url), (b) => pdfHex(b, 2)).join("")}>>>`
        : `/Dest[${firstPage + page * 3} 0 R/Fit]`;
      const ref = nextLink++;
      obj(ref, `/Type/Annot/Subtype/Link/Rect[${rect.map((v) => v.toFixed(3)).join(" ")}]/Border[0 0 0]${dest}`);
      return `${ref} 0 R`;
    });
    obj(n, `/Type/Page/Parent 2 0 R/MediaBox[0 0 ${w} ${h + 2 * margin}]/Contents ${n + 1} 0 R/Resources<</XObject<</P ${n + 2} 0 R>>${resources}>>${annots.length ? `/Annots[${annots.join(" ")}]` : ""}`);
    obj(n + 1, "", enc.encode(`q ${w} 0 0 ${h} 0 ${margin} cm /P Do Q\n${pdfText(p.text, codes, h, scale, margin)}`));
    obj(n + 2, `/Type/XObject/Subtype/Image/Width ${p.pw}/Height ${p.ph}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode`, p.jpg);
  });
  const xref = len;
  put(`xref\n0 ${at.length}\n0000000000 65535 f \n${at.slice(1).map((o) => String(o).padStart(10, "0") + " 00000 n \n").join("")}trailer\n<</Size ${at.length}/Root 1 0 R>>\nstartxref\n${xref}\n%%EOF\n`);
  const out = new Uint8Array(len); let k = 0;
  for (const u of parts) { out.set(u, k); k += u.length; }
  return out;
}
async function exportPdf() {
  toast(tr("Preparando el PDF…"));
  const pages = [];
  for (const p of await pagesToCanvas(2, true)) pages.push({ jpg: await blobOf(p.canvas, "image/jpeg"), w: p.w, h: p.h, pw: p.canvas.width, ph: p.canvas.height, text: p.text, links: p.links });
  return saveBin(safeName(S.report.title || $("#projname").value) + ".pdf", "application/pdf", pdfFile(pages));
}

/* ---------- PowerPoint .pptx: one slide per page, the page as a picture, notes with the page's content ---------- */
const NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';
const REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const rels = (a) => XH + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + a.map(([id, t, tg, external, full]) => `<Relationship Id="${id}" Type="${full || `${REL}/${t}`}" Target="${esc(tg)}"${external ? ' TargetMode="External"' : ""}/>`).join("") + "</Relationships>";
const THEME = XH + '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Binam Data"><a:themeElements><a:clrScheme name="Binam Data"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="252423"/></a:dk2><a:lt2><a:srgbClr val="F3F2F1"/></a:lt2><a:accent1><a:srgbClr val="118DFF"/></a:accent1><a:accent2><a:srgbClr val="12239E"/></a:accent2><a:accent3><a:srgbClr val="E66C37"/></a:accent3><a:accent4><a:srgbClr val="6B007B"/></a:accent4><a:accent5><a:srgbClr val="E044A7"/></a:accent5><a:accent6><a:srgbClr val="744EC2"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="Binam Data"><a:majorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Binam Data"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>';
const GRP = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>';
const CLRMAP = '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>';
const SW = 12192000, SH = 6858000;
const ADDIN_ID = "6f0c2a9e-3b7d-4f51-9a52-0c8d1e6b4a10"; // el mismo que tools/pptx-vivo/manifest.xml
const WE = "http://schemas.microsoft.com/office/webextensions/webextension/2010/11";
/* Parte del complemento de contenido ([MS-OWEXML] 2.2.7): referencia, datos (`settings.get("binamData")`) e imagen de reserva. */
const webext = (i, data) => XH + `<we:webextension xmlns:we="${WE}" id="{B1C4D1F2-5F0A-4C8E-9D35-${String(i + 1).padStart(12, "0")}}"><we:reference id="${ADDIN_ID}" version="1.0.0.0" store="developer" storeType="Registry"/><we:alternateReferences/><we:properties><we:property name="binamData" value="${esc(JSON.stringify(data))}"/></we:properties><we:bindings/><we:snapshot xmlns:r="${REL}" r:embed="rId1"/></we:webextension>`;
function pptx(slides, pack = zip) { const SH = slides.length ? Math.round(SW * slides[0].h / slides[0].w) : 6858000; // el tamaño de la diapositiva sigue la proporción de la primera página
  // slides: [{ png, w, h, notes, alt?, links?, hidden?, clear?: diapositiva a la que vuelve un clic en el fondo,
  //            hot?: [{ slide, pts: [[x,y]…] }] (zonas sobre los datos), addin?: datos del complemento }]
  const F = [], ct = [];
  const add = (name, data, type) => { F.push({ name, data }); if (type) ct.push(`<Override PartName="/${name}" ContentType="${type}"/>`); };
  const O = "application/vnd.openxmlformats-officedocument.presentationml.";
  add("_rels/.rels", rels([["rId1", "officeDocument", "ppt/presentation.xml"]]));
  add("ppt/presentation.xml", XH + `<p:presentation ${NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst><p:sldIdLst>${slides.map((_, i) => `<p:sldId id="${256 + i}" r:id="rId${i + 3}"/>`).join("")}</p:sldIdLst><p:sldSz cx="${SW}" cy="${SH}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`, O + "presentation.main+xml");
  add("ppt/_rels/presentation.xml.rels", rels([["rId1", "slideMaster", "slideMasters/slideMaster1.xml"], ["rId2", "notesMaster", "notesMasters/notesMaster1.xml"], ...slides.map((_, i) => [`rId${i + 3}`, "slide", `slides/slide${i + 1}.xml`])]));
  add("ppt/slideMasters/slideMaster1.xml", XH + `<p:sldMaster ${NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>${GRP}</p:spTree></p:cSld>${CLRMAP}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>`, O + "slideMaster+xml");
  add("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels([["rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"], ["rId2", "theme", "../theme/theme1.xml"]]));
  add("ppt/slideLayouts/slideLayout1.xml", XH + `<p:sldLayout ${NS} type="blank" preserve="1"><p:cSld name="En blanco"><p:spTree>${GRP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`, O + "slideLayout+xml");
  add("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels([["rId1", "slideMaster", "../slideMasters/slideMaster1.xml"]]));
  add("ppt/notesMasters/notesMaster1.xml", XH + `<p:notesMaster ${NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>${GRP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Marcador de notas"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="es-ES"/></a:p></p:txBody></p:sp></p:spTree></p:cSld>${CLRMAP}</p:notesMaster>`, O + "notesMaster+xml");
  add("ppt/notesMasters/_rels/notesMaster1.xml.rels", rels([["rId1", "theme", "../theme/theme2.xml"]]));
  add("ppt/theme/theme1.xml", THEME, "application/vnd.openxmlformats-officedocument.theme+xml");
  add("ppt/theme/theme2.xml", THEME, "application/vnd.openxmlformats-officedocument.theme+xml");
  let addins = 0;
  slides.forEach((s, i) => {
    const n = i + 1, k = Math.min(SW / s.w, SH / s.h), cx = Math.round(s.w * k), cy = Math.round(s.h * k), ox = Math.round((SW - cx) / 2), oy = Math.round((SH - cy) / 2);
    const links = [], media = `image${n}.${s.png[0] === 0xff ? "jpeg" : "png"}`; // JPEG en las diapositivas interactivas: pesan mucho menos
    let shape = 3;
    const rel = (type, target, external, full) => { const id = `rId${links.length + 4}`; links.push([id, type, target, external, full]); return id; };
    const jump = (page) => ({ id: rel("slide", `slide${page + 1}.xml`), action: ' action="ppaction://hlinksldjump"' });
    /* forma invisible con hipervínculo: rectángulo, o polígono (así un sector no tapa a sus vecinos) */
    const hit = (name, { id, action }, x, y, w, h, pts) => {
      const W = Math.max(1, Math.round(w * k)), H = Math.max(1, Math.round(h * k));
      const at = ([px, py]) => `<a:pt x="${Math.round((px - x) * k)}" y="${Math.round((py - y) * k)}"/>`;
      const geom = pts ? `<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="${W}" h="${H}"><a:moveTo>${at(pts[0])}</a:moveTo>${pts.slice(1).map((p) => `<a:lnTo>${at(p)}</a:lnTo>`).join("")}<a:close/></a:path></a:pathLst></a:custGeom>` : '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>';
      const no = shape++;
      return `<p:sp><p:nvSpPr><p:cNvPr id="${no}" name="${esc(name)} ${no - 2}"><a:hlinkClick r:id="${id}"${action}/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="${ox + Math.round(x * k)}" y="${oy + Math.round(y * k)}"/><a:ext cx="${W}" cy="${H}"/></a:xfrm>${geom}<a:solidFill><a:srgbClr val="FFFFFF"><a:alpha val="0"/></a:srgbClr></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>`;
    };
    let overlays = "";
    if (Number.isInteger(s.clear)) overlays += hit(tr("Quitar la selección"), jump(s.clear), 0, 0, s.w, s.h);
    for (const { pts, slide, rect } of s.hot || []) {
      const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]), x = Math.min(...xs), y = Math.min(...ys);
      overlays += hit(tr("Dato"), jump(slide), x, y, Math.max(...xs) - x, Math.max(...ys) - y, rect ? null : pts);
    }
    for (const { x, y, w, h, page, url } of exportLinks(s.links, slides.length)) overlays += hit(tr("Vínculo"), url ? { id: rel("hyperlink", url, true), action: "" } : jump(page), x, y, w, h);
    const pic = `<p:pic><p:nvPicPr><p:cNvPr id="2" name="${esc(tr("Página {0}", n))}" descr="${esc(s.alt || "")}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="${ox}" y="${oy}"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>`;
    let body = pic + overlays;
    if (s.addin) {
      /* [MS-PPTX] 2.2.13: quien entienda complementos muestra el visor; el resto, la imagen y sus zonas */
      const part = ++addins, id = rel("webextension", `../webextensions/webextension${part}.xml`, false, "http://schemas.microsoft.com/office/2011/relationships/webextension");
      body = `<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:we="${WE}" xmlns:pca="http://schemas.microsoft.com/office/powerpoint/2013/contentapp" Requires="we pca"><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="${esc(tr("Informe de Binam Data"))}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="${ox}" y="${oy}"/><a:ext cx="${cx}" cy="${cy}"/></p:xfrm><a:graphic><a:graphicData uri="${WE}"><we:webextensionref r:id="${id}"/></a:graphicData></a:graphic></p:graphicFrame></mc:Choice><mc:Fallback>${body}</mc:Fallback></mc:AlternateContent>`;
      add(`ppt/webextensions/webextension${part}.xml`, webext(part - 1, s.addin), "application/vnd.ms-office.webextension+xml");
      add(`ppt/webextensions/_rels/webextension${part}.xml.rels`, rels([["rId1", "image", `../media/${media}`]]));
    }
    add(`ppt/slides/slide${n}.xml`, XH + `<p:sld ${NS}${s.hidden ? ' show="0"' : ""}><p:cSld><p:spTree>${GRP}${body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`, O + "slide+xml");
    add(`ppt/slides/_rels/slide${n}.xml.rels`, rels([["rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"], ["rId2", "image", `../media/${media}`], ["rId3", "notesSlide", `../notesSlides/notesSlide${n}.xml`], ...links]));
    add(`ppt/notesSlides/notesSlide${n}.xml`, XH + `<p:notes ${NS}><p:cSld><p:spTree>${GRP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notas"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>${String(s.notes || "").split("\n").map((l) => `<a:p><a:r><a:rPr lang="es-ES"/><a:t>${esc(l)}</a:t></a:r></a:p>`).join("")}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>`, O + "notesSlide+xml");
    add(`ppt/notesSlides/_rels/notesSlide${n}.xml.rels`, rels([["rId1", "notesMaster", "../notesMasters/notesMaster1.xml"], ["rId2", "slide", `../slides/slide${n}.xml`]]));
    F.push({ name: `ppt/media/${media}`, data: s.png });
  });
  F.unshift({ name: "[Content_Types].xml", data: XH + `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/>${ct.join("")}</Types>` });
  return pack(F);
}
function notesOf(pg) {
  const t = (v) => (window.fo && fo(v, "title", "text")) || "";
  const lines = [`Página: ${pg.name || pg.id || ""}`, tr("Generado por Binam Data: la página es una imagen estática (los filtros, segmentaciones y marcadores no son interactivos)."), ""];
  for (const v of pg.visuals) lines.push(`- ${v.type}${t(v) ? ": " + t(v) : ""}`);
  return lines.join("\n");
}
async function exportPptx() {
  toast(tr("Preparando PowerPoint…"));
  const slides = [];
  for (const [i, p] of (await pagesToCanvas(2, false, true)).entries()) {
    slides.push({ png: await blobOf(p.canvas), w: p.w, h: p.h, links: p.links,
      notes: notesOf(S.report.pages[i]), alt: tr("Página ") + (p.name || i + 1) });
  }
  return saveBin(safeName(S.report.title || $("#projname").value) + ".pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation", pptx(slides));
}

/* ---------- semantic model: BIM / TMDL ---------- */
async function exportModel(kind) {
  try {
    await saveReport?.();
    if (kind === "tmdl" && NATV()) {
      // solo una carpeta elegida en el cuadro nativo queda autorizada para escribir (R72); dentro se crea «<nombre>_TMDL», sin sobrescribir
      const r = await NATV().call("pickfolder");
      if (!r || !r.path) return false;
      if (!await PROT.exportar()) return false;
      const x = await api("POST", "/api/export_model", { kind, dir: r.path }); toast(tr("Modelo TMDL guardado: ") + x.dir); return true;
    }
    const x = await api("POST", "/api/export_model", { kind });
    if (kind === "bim") return await saveFile(x.files[0].path, "application/json", x.files[0].text);
    return await saveBin(x.name + "_TMDL.zip", "application/zip", zip(x.files.map((f) => ({ name: f.path, data: f.text }))));
  } catch (e) { toast(e.message, true); return false; }
}

const guard = (f) => async (...a) => { try { return await f(...a); } catch (e) { toast(e.message || String(e), true); return false; } };
window.OBX = { zipSmall, pagesToCanvas, canvasImage, blobOf, notesOf, safeName, zip, crc32, xlsx, csvText, pptx, exportData, exportDialog, exportDialogExt, exportDesktop, DESK_LINES, pagePng, visualPng, exportPng, exportPptx, exportPdf, exportModel, saveBin };
Object.assign(ACT, {
  pdf: guard(exportPdf), png: guard(() => exportPng({ all: false })), pngall: guard(() => exportPng({ all: true })), pptx: guard(exportPptx),
  exportext: (id) => exportDialogExt(S.report.pages.flatMap((g) => g.visuals).find((v) => v.id === (id || S.sel))),
  exportbim: () => exportModel("bim"), exporttmdl: () => exportModel("tmdl"),
});

/* Archivo > Exportar > «Extensiones de Binam Data» (propias; Desktop 2.160 solo ofrece «Plantilla de Power BI» y «Exportar a PDF», notes/41 A).
   Mismo marcado .mdl-menu que los menús desplegables de la cinta (chrome.js). */
function obxMenu() {
  document.querySelectorAll(".mdl-menu").forEach((x) => x.remove());
  const ev = window.event, b = (ev && ev.target && ev.target.closest && ev.target.closest(".rbtn")) || document.body, r = b.getBoundingClientRect();
  const v = S.sel && visual(S.sel);
  const it = (t, fn, dis, tip) => h("button", { role: "menuitem", disabled: !!dis, title: tip || "", onclick: () => { m.remove(); fn(); } }, t);
  const m = h("div", { class: "mdl-menu", role: "menu", "data-menu": "obxext", style: `left:${r.left}px;top:${r.bottom}px` },
    h("div", { class: "mdl-mh" }, tr("Extensiones propias de Binam Data")),
    it(tr("Imagen PNG de la página actual"), () => ACT.png(), false, tr("PNG de la página actual")),
    it(tr("Imagen PNG de todas las páginas"), () => ACT.pngall(), false, tr("Un PNG por página, en un .zip")),
    it("Modelo BIM (.bim)", () => ACT.exportbim(), false, tr("Modelo semántico como model.bim")),
    it("Modelo TMDL", () => ACT.exporttmdl(), false, tr("Modelo semántico como carpeta TMDL")),
    h("hr"),
    it(tr("Datos de un objeto visual (.xlsx, datos subyacentes)…"), () => ACT.exportext(v && v.id), !v, tr("Resumen/subyacentes y .xlsx del objeto visual seleccionado (extensión de Binam Data)")));
  document.body.append(m);
  setTimeout(() => document.addEventListener("click", () => m.remove(), { once: true }), 0);
}
ACT.obxext = obxMenu;

/* «Exportar datos» solo desde el menú «…» del visual (medido en Desktop 2.160, notes/41 A): se quita del menú
   contextual de clic derecho (interact.js) y de la pestaña contextual «Datos y detalles» (aquí, envolviendo CTXX). */
const CTXX0 = CTXX;
CTXX = (ctx) => CTXX0(ctx).map(([n, f]) => [n, () => f().map((g) => ({ ...g, items: (g.items || []).filter((it) => !(it && it.act === "exportdata")) }))]);
})();
