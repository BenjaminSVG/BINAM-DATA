// Fidelidad del informe muestra A (notes/53 filas 2, 6, 7 y 10): capas (z), tarjetas, segmentaciones desplegables y graficos.
// Necesita una copia del PBIX original de siete páginas en BINAM_SAMPLE_A_PBIX y un servidor con BINAM_CONVERT.
//   node ui_sample_a.mjs <url>
import { createRequire } from "node:module";
import fs from "node:fs";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:9033";
const src = process.env.BINAM_SAMPLE_A_PBIX;
const savedSelection = process.env.BINAM_SAMPLE_A_SELECTION;
if (!savedSelection || !src || !fs.existsSync(src)) { console.log("SKIP: define BINAM_SAMPLE_A_PBIX con la ruta de una copia de muestra A.pbix"); console.log("0 passed, 0 failed"); process.exit(0); }

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1920, height: 1080 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

await p.goto(url, { waitUntil: "domcontentloaded" });
await p.waitForSelector("#menutabs .mt");
await p.waitForTimeout(600);
const imp = await p.evaluate(async (f) => {
  let r = await api("POST", "/api/import_pbip", { path: f });
  if (r.status === "pending_confirmation") r = await api("POST", "/api/import_pbip", { path: f, confirm_paths: r.external_paths });
  S.page = 0; S.sel = S.cross = null; await loadAll();
  return { ok: !!r.ok, pages: S.report.pages.map((x) => x.name) };
}, src.replace(/\\/g, "/"));
check(imp.ok && imp.pages.length >= 3, "el .pbix de muestra A se importa (" + imp.pages.length + " paginas)");
check(await p.evaluate(() => page().name) === "Dashboard", "muestra A abre en la página guardada Dashboard");
const go = async (name) => {
  await p.evaluate((n) => { S.page = S.report.pages.findIndex((x) => x.name === n); S.sel = S.cross = null; renderAll(); }, name);
  await p.waitForTimeout(1800);
};

/* ---- fila 2: orden de capas ---- */
for (const pg of ["Home", "Dashboard"]) {
  await go(pg);
  const r = await p.evaluate(() => {
    const zs = new Map(page().visuals.map((v) => [v.id, v.pbi?.z]));
    const ids = [...document.querySelectorAll("#canvas > .visual")].map((e) => e.dataset.id);
    const seq = ids.map((i) => zs.get(i)).filter((z) => typeof z === "number");
    const bad = seq.filter((z, i) => i && z < seq[i - 1]).length;
    return { n: ids.length, withZ: seq.length, bad };
  });
  check(r.n > 5 && r.withZ === r.n && r.bad === 0, `${pg}: ${r.n} visuales pintados en el orden z del informe (fuera de orden: ${r.bad})`);
}

/* ---- fila 2 (formas): el relleno guardado (color del tema + transparencia) y las esquinas redondeadas ---- */
await go("Dashboard");
const sel = (z, css) => p.evaluate(([z, css]) => { const v = page().visuals.find((x) => x.pbi?.z === z); const e = document.querySelector(`#canvas > .visual[data-id="${v.id}"] ${css}`); if (!e) return null; const c = getComputedStyle(e); return { fill: e.getAttribute("fill") || c.fill, bg: c.backgroundColor, color: c.color, fs: c.fontSize, border: getComputedStyle(e.closest(".visual")).borderTopColor, text: e.textContent, html: e.outerHTML.slice(0, 300) }; }, [z, css]);
const shape = await sel(22000, ".shape-vb *[fill]");
check(shape && /rgba\(10, ?108, ?253, ?0\.05\d*\)/.test(shape.html + shape.fill), "forma 22000: relleno azul del tema al 95 % de transparencia (no el gris solido por defecto): " + (shape ? shape.html.slice(0, 120) : "sin svg"));
check(/rx=/.test(shape?.html || "") || (await p.evaluate(() => !!document.querySelector(".shape-vb rect[rx]"))), "formas 'rectangleRounded' con esquinas redondeadas");

/* ---- fila 6: tarjetas con el formato que guarda el informe ---- */
const card = await sel(12000, ".card-wrap");
const val = await sel(12000, ".card-val");
check(card && card.bg === "rgba(0, 0, 0, 0)", "tarjeta 12000: fondo transparente (fillCustom.show = false), no el blanco por defecto (" + card?.bg + ")");
check(card && /transparent|rgba\(0, 0, 0, 0\)/.test(card.border), "tarjeta 12000: sin borde (outline.show = false): " + card?.border);
check(val && val.color === "rgb(255, 255, 255)" && val.fs === "60px", `tarjeta 12000: valor en blanco del tema (ThemeDataColor 0) de 45 pt = 60 px (${val?.color} ${val?.fs})`);
const total = await sel(31000, ".card-val");
check(total && total.color === "rgb(0, 0, 0)" && total.fs === "60px", `tarjeta 31000: valor en negro del tema (ThemeDataColor 1) de 60 px (${total?.color} ${total?.fs})`);
const cc = await sel(43000, ".card-val");
check(cc && cc.fs === "36px", `tarjeta clasica 43000: valor de 27 pt = 36 px (${cc?.fs})`);

/* ---- fila 7: segmentaciones desplegables con titulo y seleccion guardada ---- */
const dateHdr = await sel(14000, ".pbi-slicer-header"), dateBox = await sel(14000, ".sl-dd");
check(dateHdr?.text === "Date" && dateBox?.text === "2025 (Year) + April (Month)", `segmentacion de fechas: titulo "Date" y cuadro "2025 (Year) + April (Month)" (${dateHdr?.text} | ${dateBox?.text})`);
const patHdr = await sel(51000, ".pbi-slicer-header"), patBox = await sel(51000, ".sl-dd");
check(patHdr === null && patBox?.text === savedSelection, `segmentacion PatientName: sin titulo (header.show = false) y con el paciente guardado (${patBox?.text})`);
const noFilter = await p.evaluate(() => { const sl = page().visuals.find((x) => x.pbi?.z === 51000), tg = page().visuals.find((x) => x.pbi?.z === 42000); return { sel: sl.selected, none: Object.values(sl.interactions?.to || {}).includes("none"), leaks: filtersFor(tg).some((f) => f.column === "PatientName") }; });
check(noFilter.sel?.[0] === savedSelection && noFilter.none && !noFilter.leaks, "la seleccion guardada no filtra a los visuales con interaccion «Ninguno» (anillo)");
check(dateBox && (await p.evaluate(() => getComputedStyle(document.querySelector(".pbi-slicer-vb .sl-dd")).borderTopColor)) === "rgb(217, 217, 217)", "cuadro desplegable de borde fino y claro");

/* ---- fila 10: graficos, anillo y mapa de calor ---- */
await p.waitForFunction(() => [41000, 42000, 11000].every((z) => {
  const v = page().visuals.find((x) => x.pbi?.z === z);
  const el = document.querySelector(`#canvas > .visual[data-id="${v?.id}"]`);
  return z === 11000 ? el?.querySelector("td.pbi-heat") : el?.querySelector(".vz .mk");
}));
const title = await p.evaluate(() => { const v = page().visuals.find((x) => x.pbi?.z === 41000); const e = document.querySelector(`#canvas > .visual[data-id="${v.id}"]`); const t = e.querySelector(".vh"), lg = e.querySelector(".vlegend"), sv = e.querySelector("svg.vz"); return { text: t.textContent, empty: t.classList.contains("empty"), legendAbove: !!lg && !!sv && lg.getBoundingClientRect().top < sv.getBoundingClientRect().top }; });
check(title.text === "Inpatient Count y Outpatient Count por Day Name" && !title.empty && title.legendAbove, `columnas: titulo automatico "A y B por C" y leyenda encima del grafico (${title.text}, leyenda arriba: ${title.legendAbove})`);
const bars = await p.evaluate(() => {
  const v = page().visuals.find((x) => x.pbi?.z === 41000), el = document.querySelector(`#canvas > .visual[data-id="${v.id}"]`);
  const rects = [...el.querySelectorAll(".marks rect.bar")].map((e) => [Number(e.getAttribute("x")), Number(e.getAttribute("width"))]).sort((a, b) => a[0] - b[0]);
  const [[x, w], [next], [third]] = rects;
  return { inset: (el.querySelector("svg.vz").getBoundingClientRect().x - el.getBoundingClientRect().x) / S.zEff + x, w, slot: third - x, gutter: next - x - w };
});
check(bars.inset >= 39 && bars.inset <= 50 && bars.w / bars.slot > 0.34 && bars.w / bars.slot < 0.40 && bars.gutter > 0, "columnas: margen, ancho y separación del par de barras en la escala medida (" + JSON.stringify(bars) + ")");
const donut = await p.evaluate(() => { const v = page().visuals.find((x) => x.pbi?.z === 42000); const e = document.querySelector(`#canvas > .visual[data-id="${v.id}"]`); const paths = [...e.querySelectorAll("svg.vz path")].map((q) => q.getAttribute("fill")), labels = [...e.querySelectorAll("svg.vz text")].map((q) => q.textContent), t = e.querySelector(".vh"); return { paths, labels, title: t.textContent, ratio: (() => { const d = e.querySelector("svg.vz path")?.getAttribute("d") || ""; const n = d.match(/A ([\d.]+) [\d.]+ 0 \d 1/g) || [], m = d.match(/A ([\d.]+) [\d.]+ 0 \d 0/g) || []; return n.length && m.length ? parseFloat(m[0].split(" ")[1]) / parseFloat(n[0].split(" ")[1]) : 0; })() }; });
check(donut.paths.some((c) => /eeccbd/i.test(c)) && donut.paths.some((c) => /^#e6e6e6$/i.test(c)), "anillo: colores por categoria del informe (Awaiting Test #EECCBD y Cancelled = blanco -10 %): " + donut.paths.join(" "));
const locale = process.env.BINAM_LOCALE || await p.evaluate(() => document.documentElement.dataset.locale || navigator.language);
const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 2 });
const expectedLabels = [7, 13, 42, 119].map((n) => `${n} (${number.format(n / 181 * 100)}%)`);
check([...donut.labels].sort().join("|") === expectedLabels.sort().join("|"), "anillo: etiquetas «valor (porcentaje)» sin ceros finales: " + donut.labels.join(" | "));
check(donut.ratio > 0.74 && donut.ratio < 0.82, "anillo: radio interno 78 % (innerRadiusRatio): " + donut.ratio.toFixed(2));
check(donut.title === "", "anillo: titulo oculto (title.show = false) no deja texto fuera del visual");
const heat = await p.evaluate(() => { const v = page().visuals.find((x) => x.pbi?.z === 11000); const tds = [...document.querySelectorAll(`#canvas > .visual[data-id="${v.id}"] td.pbi-heat`)]; const bgs = new Set(tds.map((t) => t.style.backgroundColor)); return { n: tds.length, distinct: bgs.size, hidden: tds.every((t) => t.style.color === t.style.backgroundColor), gutters: tds.every((t) => { const css = getComputedStyle(t); return css.borderRightWidth === "4px" && css.borderBottomWidth === "4px"; }) }; });
const matrix = await p.evaluate(() => {
  const body = document.querySelector('[data-id="36c2d015b80881a8fc6b"] .vb');
  const table = body.querySelector("table.matrix");
  const rect = table.getBoundingClientRect();
  const label = document.querySelector('[data-id="d897c406fa0cc416c234"]').getBoundingClientRect();
  const card = document.querySelector('[data-id="1e3f77f386188600f4e3"]');
  const title = document.querySelector('[data-id="3b4f6150b7f4354e7258"]');
  return {
    days: [...table.querySelectorAll("tbody .mlab")].map((e) => e.textContent),
    weeks: [...table.tHead.rows[0].cells].slice(1).map((c) => c.textContent),
    hiddenHeaders: [...table.tHead.querySelectorAll("th span")].length === 28 &&
      [...table.tHead.querySelectorAll("th span")].every((e) => getComputedStyle(e).visibility === "hidden"),
    hiddenValues: [...table.querySelectorAll("td.num")].every((e) => e.textContent === ""),
    scroll: [body.scrollWidth - body.clientWidth, body.scrollHeight - body.clientHeight],
    gap: (Math.min(label.left, card.getBoundingClientRect().left) - rect.right) / S.zEff,
    card: card.innerText.trim(),
    width: rect.width / S.zEff,
    rowHeight: table.tBodies[0].rows[0].getBoundingClientRect().height / S.zEff,
    title: title.innerText.replace(/\s/g, ""),
    first: table.tBodies[0].rows[0].cells[1].style.backgroundColor,
    blank: table.tBodies[0].rows[0].cells[20].style.backgroundColor,
  };
});
check(matrix.days.join(",") === "Fri,Mon,Thu,Tue,Wed" &&
  matrix.weeks.join(",") === "1,10,11,12,13,14,15,16,17,18,19,2,20,21,22,23,24,25,26,27,3,4,5,6,7,8,9",
  "matriz de calor: 5 dias y 27 semanas en el orden de Desktop");
check(matrix.scroll.every((x) => x === 0) && matrix.gap >= 0 && matrix.card === "2" && matrix.width >= 740 && matrix.width <= 775 &&
  matrix.rowHeight >= 20 && matrix.rowHeight <= 24, "matriz de calor: geometria de Desktop, sin scroll y antes de la tarjeta (" + JSON.stringify(matrix) + ")");
check(matrix.title === "VISITSLOADOVERTIME" && matrix.hiddenHeaders && matrix.hiddenValues &&
  matrix.first === "rgb(59, 138, 253)" && matrix.blank === "rgb(189, 217, 254)", "matriz de calor: titulo, cabecera, valores y colores de Desktop");
check(heat.n >= 50 && heat.distinct >= 5 && heat.hidden && heat.gutters, `matriz de calor: ${heat.n} celdas con degradado (${heat.distinct} tonos), números ocultos y separaciones de 4 px`);

/* ---- imagenes (visual.src data URI del conversor): se dibujan con ajuste, transparencia y alt; nada que no sea data:image base64 ---- */
const imgs = await p.evaluate(() => page().visuals.filter((x) => x.type === "image").map((x) => { const e = document.querySelector(`#canvas > .visual[data-id="${x.id}"]`), im = e.querySelector("img"); return { has: !!im, ok: !!im && im.naturalWidth > 0, bg: getComputedStyle(e.querySelector(".vb")).backgroundColor, src: im?.getAttribute("src").slice(0, 15), alt: im?.hasAttribute("alt") }; }));
check(imgs.length >= 15 && imgs.every((i) => i.has && i.ok && i.src === "data:image/png;" && i.alt), `Dashboard: ${imgs.length} visuales image dibujados desde src (todos cargan, con alt)`);
check(imgs.every((i) => i.bg === "rgba(0, 0, 0, 0)"), "las imagenes no llevan el fondo gris del marcador de posicion");
const imgRules = await p.evaluate(() => {
  const x = page().visuals.find((q) => q.type === "image"), el = () => document.querySelector(`#canvas > .visual[data-id="${x.id}"]`), good = x.src, fit0 = x.fit, out = {};
  x.fit = "fill"; x.transparency = 50; x.alt = "Logo <b>x</b>"; redrawVisual(x);
  const im = el().querySelector("img"); out.fit = im.style.objectFit; out.op = im.style.opacity; out.alt = im.getAttribute("alt"); out.noHtml = !el().querySelector("img b");
  for (const bad of ["javascript:alert(1)", "https://example.com/a.png", "data:text/html;base64,PGI+", "data:image/png;base64,@@@"]) { x.src = bad; redrawVisual(x); out["bad:" + bad.slice(0, 12)] = !el().querySelector("img"); }
  x.src = good; if (fit0 === undefined) delete x.fit; else x.fit = fit0; x.transparency = 0; redrawVisual(x);
  return out;
});
check(imgRules.fit === "fill" && imgRules.op === "0.5" && imgRules.alt === "Logo <b>x</b>" && imgRules.noHtml, `imagen: ajuste «fill», transparencia 50 = opacidad 0.5 y alt como texto (${imgRules.fit} ${imgRules.op} ${imgRules.alt})`);
check(Object.entries(imgRules).filter(([k]) => k.startsWith("bad:")).every(([, v]) => v === true), "imagen: se rechazan javascript:, URLs externas, data:text/html y base64 invalido: " + JSON.stringify(Object.fromEntries(Object.entries(imgRules).filter(([k]) => k.startsWith("bad:")))));

/* ---- matriz de calor sin totales (subTotals.rowSubtotals / columnSubtotals = false) ---- */
const tot = await p.evaluate(() => { const x = page().visuals.find((q) => q.pbi?.z === 11000), e = document.querySelector(`#canvas > .visual[data-id="${x.id}"]`); return { foot: !!e.querySelector("tfoot"), totalText: [...e.querySelectorAll("th,td")].some((c) => c.textContent.trim() === "Total"), rows: e.querySelectorAll("tbody tr").length }; });
check(!tot.foot && !tot.totalText && tot.rows === 5, `matriz de calor: sin fila ni columna Total como Desktop (tfoot ${tot.foot}, texto Total ${tot.totalText}, filas ${tot.rows})`);

/* ---- color condicional de formas por medida (Conditional.Cases): >= 0 verde, < 0 rojo, sin valor transparente ---- */
const cond = await p.evaluate(async () => {
  const x = page().visuals.find((q) => q.pbi?.z === 15000), orig = window.api, out = {};
  const fillOf = () => document.querySelector(`#canvas > .visual[data-id="${x.id}"] g[fill]`).getAttribute("fill");
  try {
    for (const [k, val] of [["pos", 12.5], ["neg", -3], ["none", null]]) {
      window.api = async (m, u, b) => (u === "/api/query" ? { columns: ["m"], rows: [[val]] } : orig(m, u, b));
      redrawVisual(x); await new Promise((r) => setTimeout(r, 300)); out[k] = fillOf();
    }
  } finally { window.api = orig; }
  return out;
});
check(/^rgba\(163,250,225,0\.57/.test(cond.pos) && /^rgba\(239,181,185,0\.57/.test(cond.neg) && /^rgba\(10,108,253,0\.57/.test(cond.none), "forma 15000: medida >= 0 -> #A3FAE1, < 0 -> #efb5b9 (43 % de transparencia), sin valor -> color del tema, como Desktop (R93): " + JSON.stringify(cond));

/* ---- estudio de render (notes/56): grupos, textos con TextRuns, imagenes, botones, navegador, barra de progreso y filas de tarjetas ---- */
await go("Dashboard");
const st = await p.evaluate(() => {
  const by = (z, t) => page().visuals.find((x) => x.pbi?.z === z && (!t || x.type === t)), el = (z) => document.querySelector(`#canvas > .visual[data-id="${by(z).id}"]`), pb = document.querySelector("#pagebox").getBoundingClientRect();
  const rel = (e) => { const r = e.getBoundingClientRect(); return { x: Math.round(r.x - pb.x), y: Math.round(r.y - pb.y), w: Math.round(r.width), h: Math.round(r.height) }; };
  const nav = el(55000), items = [...nav.querySelectorAll(".nav-b")].map((b) => b.getBoundingClientRect().top);
  const btn = el(56001), sidebar = el(0).querySelector("img"), tx = el(20000).querySelector(".tbx, .pbi-paragraph");
  return {
    presc: rel(el(52000)), prescTitle: rel(document.querySelector('#canvas > .visual[data-id="' + by(53000, "textbox").id + '"]')), groupFlag: by(52000).pbi.groupOffset, 
    space: tx ? getComputedStyle(tx).whiteSpace : null, spaced: el(20000).innerText,
    imgBg: getComputedStyle(el(5000)).backgroundColor, imgBd: getComputedStyle(el(5000)).borderTopColor, shBd: getComputedStyle(el(56000)).borderTopColor,
    btnText: btn.querySelector(".btn-t")?.textContent, btnBg: getComputedStyle(btn.querySelector(".vb")).backgroundColor, btnIcon: btn.querySelector("svg path")?.getAttribute("d")?.length > 5,
    navV: nav.querySelector(".nav-vb")?.classList.contains("v"), navStack: items.length === 7 && items.every((t, i) => !i || t > items[i - 1] + 20),
    fit: sidebar?.style.objectFit, progress: el(17000).querySelectorAll(".pg-seg").length, rows: el(45000).querySelectorAll(".mrc-card.imp").length,
    rowTitle: el(45000).querySelector(".mrc-t")?.textContent,
    rowTile: (() => {
      const row = el(45000).querySelector(".mrc-card.imp");
      const tile = row?.querySelector(".mrc-vals");
      return row && tile && [row.dataset.header, getComputedStyle(row).backgroundColor, getComputedStyle(tile).backgroundColor];
    })(),
  };
});
check(st.groupFlag?.length === 2 && st.presc.x > 1000 && st.presc.y > 600, `visuales de un grupo: la tarjeta «Prescription» se coloca con el origen del grupo (x ${st.presc.x}, y ${st.presc.y}), no en (0, 0)`);
check(st.prescTitle.x > 1000 && st.prescTitle.y > 600, `el cuadro de texto del mismo grupo tambien (x ${st.prescTitle.x}, y ${st.prescTitle.y})`);
check(st.space === "pre-wrap" && /O V E R A L L {2,}V I S I T O R S/.test(st.spaced.replace(/ /g, " ")), "cuadros de texto con TextRuns: los espacios entre letras se conservan (pre-wrap): " + JSON.stringify(st.spaced.slice(0, 40)));
check(st.imgBg === "rgba(0, 0, 0, 0)" && /transparent|rgba\(0, 0, 0, 0\)/.test(st.imgBd) && /transparent|rgba\(0, 0, 0, 0\)/.test(st.shBd), `imagenes y formas sin el fondo blanco ni el borde del contenedor (${st.imgBg} | ${st.imgBd} | ${st.shBd})`);
check(st.btnText === "Clear all slicers" && st.btnBg === "rgb(255, 255, 255)" && st.btnIcon, `boton «Clear all slicers»: texto, relleno blanco e icono dibujado (${st.btnText} ${st.btnBg})`);
check(st.navV && st.navStack, "navegador de paginas con orientacion vertical (7 entradas apiladas)");
check(st.fit === "fill", "imagen de la barra lateral: ajuste «Fit» de Desktop = estirada al marco (" + st.fit + ")");
check(st.progress === 2, "barra apilada solo con medidas: barra de progreso de 2 tramos (" + st.progress + ")");
check(st.rowTile?.join("|") === "left|rgba(0, 0, 0, 0)|rgb(255, 255, 255)", "tarjeta de citas: hora sobre el fondo del lienzo y ficha blanca a la derecha (" + st.rowTile + ")");
check(st.rows >= 1 && !/Tdd:/.test(st.rowTitle || "T"), "tarjeta multiple con rol Rows: una fila por valor y hora con formato (" + st.rowTitle + ")");

const imageData = await p.evaluate(async () => {
  const api0 = window.api, png = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
  const v = page().visuals.find((x) => x.pbi?.z === 45000), sl = page().visuals.find((x) => x.pbi?.z === 49000);
  const body = (x) => document.querySelector(`#canvas > .visual[data-id="${x.id}"] .vb`);
  window.api = (method, url, q) => {
    if (url === "/api/query" && q.measures.length === 1) {
      if (q.measures[0].name === "Status Icon") return Promise.resolve({ rows: [["08:15", png], ["09:00", "https://example.invalid/a.png"]] });
      if (q.measures[0].column === "SymptomImageURL") return Promise.resolve({ rows: [["Fatigue", png], ["Fever", "javascript:alert(1)"]] });
    }
    return api0(method, url, q);
  };
  try {
    const c = body(v), s = body(sl);
    c.replaceChildren(); s.replaceChildren();
    await Promise.all([
      DRAW.multicard(v, c, { columns: ["VisitTime", "Selected Patient", "Selected Status (Card)"], rows: [["09:00", "A", "Pending"], ["08:15", "B", "Consultation Done"]] }, S.tick),
      DRAW.slicer(sl, s, { columns: ["SymptomName"], rows: [["Fever"], ["Fatigue"]] }, S.tick),
    ]);
    return {
      statuses: [...c.querySelectorAll(".mrc-card")].map((e) => !!e.querySelector("img.pbi-card-data-image")),
      symptoms: [...s.querySelectorAll(".tile")].map((e) => [e.textContent, !!e.querySelector("img.pbi-tile-data-image")]),
      symptomFill: getComputedStyle(s.querySelector(".tile:not(.on)")).backgroundColor,
      geometry: [getComputedStyle(c.querySelector(".mrc-card.has-img")).minHeight, getComputedStyle(c.querySelector("img.pbi-card-data-image")).width],
    };
  } finally { window.api = api0; }
});
check(JSON.stringify(imageData.statuses) === "[false,true]" && JSON.stringify(imageData.symptoms) === '[["Fever",false],["Fatigue",true]]', "las imágenes de medidas y columnas se vinculan a su fila y solo cargan datos de imagen incrustados: " + JSON.stringify(imageData));
check(imageData.geometry.join("|") === "110px|54px", "ficha e icono de cita a escala de lienzo según dk_Dashboard.png (" + imageData.geometry + ")");

check(imageData.symptomFill === "rgba(0, 0, 0, 0)", "mosaico de sintoma transparente con fillCustom.show = false (" + imageData.symptomFill + ")");

/* ---- revision notes/59: BMP, tope de src, kind no numerico, series enormes y valor unico ---- */
await go("Dashboard");
const rv = await p.evaluate(async () => {
  const out = {}, im = page().visuals.find((q) => q.type === "image"), el = (v) => document.querySelector('#canvas > .visual[data-id="' + v.id + '"]'), orig = im.src;
  im.src = "data:image/bmp;base64,Qk0="; redrawVisual(im); out.bmp = !!el(im).querySelector("img");
  im.src = "data:image/png;base64," + "A".repeat(5600001); redrawVisual(im); out.big = !el(im).querySelector("img");
  im.src = orig; redrawVisual(im);
  const sh = page().visuals.find((q) => q.pbi?.z === 15000), saved = JSON.stringify(sh.pbi.objects.fill);
  const cases = sh.pbi.objects.fill.find((r) => r.properties?.fillColor)?.properties.fillColor.solid.color.expr.Conditional.Cases;
  cases[0].Condition.Comparison.ComparisonKind = "length"; redrawVisual(sh); await new Promise((r) => setTimeout(r, 400));
  out.kind = document.querySelector('#canvas > .visual[data-id="' + sh.id + '"] g[fill]')?.getAttribute("fill");
  sh.pbi.objects.fill = JSON.parse(saved); redrawVisual(sh);
  out.ext = extent(new Array(300000).fill(2)).join(",");
  const col = page().visuals.find((q) => q.pbi?.z === 41000), api0 = window.api;
  try { window.api = async (m, u, b) => (u === "/api/query" ? { columns: ["g", "a", "b"], rows: [["x", 5, 5], ["y", 5, 5]] } : api0(m, u, b)); redrawVisual(col); await new Promise((r) => setTimeout(r, 500)); } finally { window.api = api0; }
  out.nan = /NaN/.test(el(col).innerHTML);
  redrawVisual(col);
  return out;
});
check(rv.bmp, "imagen BMP (data:image/bmp) se dibuja (H1)");
check(rv.big, "base64 por encima del tope se rechaza (H2)");
check(rv.kind !== "rgba(163,250,225,0.57)" && !/Cannot|not a function/.test(errors.join("|")), "ComparisonKind no numerico se ignora sin excepcion (H3): " + rv.kind);
check(rv.ext === "2,2", "extent sobre 300 000 valores no desborda la pila (H5): " + rv.ext);
check(rv.nan === false, "serie de valor unico (hi == lo): sin NaN en el grafico (viz.js:134)");

check(errors.length === 0, "sin errores de consola/pagina" + (errors.length ? ": " + errors.slice(0, 2).join(" | ").slice(0, 200) : ""));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
