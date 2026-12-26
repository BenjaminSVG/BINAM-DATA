// Tema del informe (JSON): importar/exportar con las claves del esquema público, validación con avisos, sin perder claves.
// node ui_theme.mjs <url>   (carga web/formats_extra.js desde disco con page.route hasta que esté en index.html)
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8910";
const here = path.dirname(fileURLToPath(import.meta.url));
const XF_SRC = fs.readFileSync(path.join(here, "../web/formats_extra.js"), "utf8");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_theme_"));

const full = {
  name: "Tema de prueba",
  dataColors: ["#0B6E4F", "#08A045", "#6BBF59", "#DDA15E", "#BC6C25", "#283618", "#FEFAE0", "#606C38"],
  background: "#FFFFFF", foreground: "#252423", tableAccent: "#0B6E4F", good: "#1AAB40", neutral: "#D9B300", bad: "#D64554",
  maximum: "#118DFF", center: "#D9B300", minimum: "#DEEFFF", null: "#FF7F48",
  firstLevelElements: "#252423", secondLevelElements: "#605E5C", thirdLevelElements: "#F3F2F1", fourthLevelElements: "#B3B0AD",
  secondaryBackground: "#C8C6C4", hyperlink: "#0078D4", visitedHyperlink: "#5C2D91",
  textClasses: { callout: { fontSize: 45, fontFace: "DIN", color: "#252423" }, title: { fontSize: 12, fontFace: "Segoe UI Semibold", color: "#252423" }, label: { fontSize: 10, fontFace: "Segoe UI", color: "#605E5C" } },
  visualStyles: { "*": { "*": { general: [{ responsive: true }], background: [{ color: { solid: { color: "#FFFFFF" } }, transparency: 0 }] } }, card: { "*": { labels: [{ fontSize: 24 }] } } },
};
const f1 = path.join(dir, "completo.json"); fs.writeFileSync(f1, JSON.stringify(full));
const f2 = path.join(dir, "parcial.json"); fs.writeFileSync(f2, JSON.stringify({ name: "Solo nombre", good: "#00AA00" }));
const f3 = path.join(dir, "sucio.json"); fs.writeFileSync(f3, "﻿" + JSON.stringify({ name: "Sucio", dataColors: ["#112233", "rojo", 5, "#445566"], foreground: "rojo", textClasses: { title: { fontSize: -1, color: "x" } }, claveNueva: { a: 1 }, visualStyles: [] }));
const f4 = path.join(dir, "roto.json"); fs.writeFileSync(f4, "{ nombre: ");

/* tema real de Desktop 2.160 («Bloom»): UTF-8 con BOM, ~3,2 MB por la imagen de fondo en base64 dentro de visualStyles.page.*.outspace.image.url (notes/40 §3) */
const bloom = {
  name: "Bloom",
  dataColors: Array.from({ length: 32 }, (_, i) => "#" + ((0x6a1b9a + i * 0x0a1c2b) & 0xffffff).toString(16).padStart(6, "0").toUpperCase()),
  tableAccent: "#6A1B9A", maximum: "#6A1B9A", center: "#F3E5F5", minimum: "#E1BEE7",
  visualStyles: {
    "*": { "*": { visualHeader: [{ show: true }], background: [{ show: false }], outspacePane: [{ foregroundColor: { solid: { color: "#252423" } }, backgroundColor: { solid: { color: "#FFFFFF" } } }], filterCard: [{ $id: "Available", transparency: 0 }, { $id: "Applied", transparency: 0 }] } },
    group: { "*": { background: [{ show: false }] } }, basicShape: { "*": { background: [{ show: false }] } }, image: { "*": { background: [{ show: false }] } },
    page: { "*": { background: [{ transparency: 100 }], outspace: [{ image: { name: "bloom.png", scaling: "Fill", url: "data:image/png;base64," + Buffer.alloc(2400000, 7).toString("base64") } }] } },
  },
};
const bloomText = "﻿" + JSON.stringify(bloom, null, 2);
const f5 = path.join(dir, "Bloom.json"); fs.writeFileSync(f5, bloomText);

const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
await p.route("**/formats_extra.js", (r) => r.fulfill({ contentType: "text/javascript", body: XF_SRC }));
await p.goto(url);
await p.waitForSelector("#menutabs .mt");
const ev = (f, a) => p.evaluate(f, a);
const load = async (file) => { const fc = p.waitForEvent("filechooser"); await ev(() => ACT.themeload()); await (await fc).setFiles(file); await p.waitForTimeout(500); };
const save = async () => { const dl = p.waitForEvent("download", { timeout: 5000 }); await ev(() => ACT.themesave()); const d = await dl; return { name: d.suggestedFilename(), json: JSON.parse(fs.readFileSync(await d.path(), "utf8")) }; };

/* ---- análisis puro ---- */
const parse = (t) => ev((t) => { const r = XF.theme.parse(t); return { ok: r.ok, e: r.errors, w: r.warnings, t: r.theme }; }, t);
let r = await parse(JSON.stringify(full)), sv;
check(r.ok && r.w.length === 0 && r.t.n === "Tema de prueba" && r.t.all.length === 8 && r.t.c.length === 5, "tema completo: sin avisos; 8 colores de datos, 5 de vista previa");
check(Object.keys(full).filter((k) => !["name", "dataColors"].includes(k)).every((k) => JSON.stringify(r.t.json[k]) === JSON.stringify(full[k])), "tema completo: todas las claves del esquema se conservan literalmente");
check(r.t.bg === "#FFFFFF", "background se aplica como fondo del tema");
r = await parse("{ roto");
check(!r.ok && /JSON/.test(r.e[0]), "JSON roto -> error claro");
r = await parse("[1,2]");
check(!r.ok, "un array no es un tema");
r = await parse(fs.readFileSync(f2, "utf8"));
check(r.ok && r.t.n === "Solo nombre" && r.t.all.length >= 2 && r.t.json.good === "#00AA00", "tema parcial (sin dataColors): conserva la paleta base y la clave dada");
r = await parse(fs.readFileSync(f3, "utf8"));
check(r.ok && r.t.all.join() === "#112233,#445566", "colores no válidos se descartan, los válidos se conservan");
check(r.w.some((x) => /dataColors/.test(x)) && r.w.some((x) => /foreground/.test(x)) && r.w.some((x) => /fontSize/.test(x)) && r.w.some((x) => /claveNueva/.test(x)) && r.w.some((x) => /visualStyles/.test(x)), "avisos: dataColors, foreground, fontSize, clave desconocida, visualStyles");
check(JSON.stringify(r.t.json.claveNueva) === '{"a":1}', "clave desconocida se conserva para exportarla");

/* ---- tema de Desktop con imagen de varios MB ---- */
check(Buffer.byteLength(bloomText) > 3.1e6, "tema Bloom de prueba: " + (Buffer.byteLength(bloomText) / 1e6).toFixed(2) + " MB, con BOM");
r = await parse(bloomText);
check(r.ok && r.w.length === 0 && r.t.n === "Bloom" && r.t.all.length === 32, "Bloom: se importa sin avisos (32 colores de datos)");
check(["tableAccent", "maximum", "center", "minimum", "visualStyles"].every((k) => JSON.stringify(r.t.json[k]) === JSON.stringify(bloom[k])), "Bloom: tableAccent, maximum, center, minimum y visualStyles (con la imagen y los $id de filterCard) se conservan literalmente");
check(await ev(() => ["name", "dataColors", "tableAccent", "maximum", "center", "minimum", "visualStyles"].every((k) => k === "name" || k === "dataColors" || XF.theme.KNOWN.has(k))), "T_KNOWN incluye todas las claves de primer nivel de Desktop");

/* ---- importar por la interfaz y exportar ---- */
await load(f5);
check((await ev(() => S.report.themeCustom && S.report.themeCustom.n)) === "Bloom", "ACT.themeload: Bloom (3 MB) se importa por la interfaz");
sv = await save();
check(sv.name === "Tema.json" && Object.keys(sv.json).join() === Object.keys(bloom).join() && JSON.stringify(sv.json.visualStyles) === JSON.stringify(bloom.visualStyles) && sv.json.dataColors.length === 32, "Bloom: «Descargar tema» devuelve las mismas claves y la imagen intacta");
const persB = await ev(async () => { await saveReport(); const rep = await api("GET", "/api/report"); return rep.themeCustom && rep.themeCustom.json && rep.themeCustom.json.visualStyles.page["*"].outspace[0].image.url.length; });
check(persB === bloom.visualStyles.page["*"].outspace[0].image.url.length, "Bloom: el servidor guarda y devuelve el tema completo (API sin recorte)");


await load(f1);
const st = await ev(() => ({ n: S.report.themeCustom && S.report.themeCustom.n, c: window.themeColors ? themeColors() : null }));
check(st.n === "Tema de prueba", "ACT.themeload: el tema queda en el informe");
check(Array.isArray(st.c) && st.c[0] === "#0B6E4F", "los gráficos usan los colores de datos del tema importado");
sv = await save();
check(sv.name === "Tema.json", "ACT.themesave descarga «Tema.json»");
check(JSON.stringify(sv.json) === JSON.stringify(full) || (JSON.stringify(Object.keys(sv.json).sort()) === JSON.stringify(Object.keys(full).sort()) && JSON.stringify(sv.json.visualStyles) === JSON.stringify(full.visualStyles) && sv.json.dataColors.join() === full.dataColors.join()), "ida y vuelta: exportar lo importado devuelve las mismas claves y valores");
fs.writeFileSync(path.join(dir, "salida.json"), JSON.stringify(sv.json));
await load(path.join(dir, "salida.json"));
const sv2 = await save();
check(JSON.stringify(sv2.json) === JSON.stringify(sv.json), "segunda vuelta idéntica (exportar es estable)");
// el informe guarda el tema y lo recupera
const persisted = await ev(async () => { await saveReport(); const rep = await api("GET", "/api/report"); return rep.themeCustom && rep.themeCustom.json && rep.themeCustom.json.good; });
check(persisted === "#1AAB40", "el tema (con sus claves) persiste en el informe del servidor");

/* ---- importaciones defectuosas por la interfaz ---- */
await load(f4);
check((await ev(() => S.report.themeCustom.n)) === "Tema de prueba", "JSON roto: no cambia el tema actual");
await load(f3);
check((await ev(() => S.report.themeCustom.n)) === "Sucio" && (await ev(() => XF.lastThemeWarnings.length)) >= 5, "tema con errores: se importa lo válido y quedan avisos");
sv = await save();
check(sv.json.claveNueva && sv.json.claveNueva.a === 1 && sv.json.dataColors.join() === "#112233,#445566", "exportar tras importar un tema sucio no pierde la clave desconocida");

/* ---- «Personalización del tema» abre el panel ---- */
await ev(() => ACT.themepane());
await p.waitForSelector('[data-themepane="1"]', { timeout: 5000 });
check(await p.locator('[data-themepane="1"]').count() === 1, "«Personalización del tema» abre el panel Tema");

check(errors.length === 0, "sin errores de consola/pagina" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
console.log(`\n${pass} pasados, ${fail} fallados`);
await b.close();
fs.rmSync(dir, { recursive: true, force: true });
