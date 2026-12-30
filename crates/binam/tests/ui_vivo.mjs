// Datos vivos (web/vivo.js y web/vivo/viewer.js): la web estática y el complemento filtran igual que la app (se comparan las
// cifras tras los mismos clics), sin peticiones de red, con datos hostiles y con un rol activo; y los tres .pptx. El XML, las
// relaciones y los tipos de contenido se validan con Python; LibreOffice (si está) los convierte a PDF con un perfil aparte.
//   node ui_vivo.mjs <url> [carpeta de capturas]
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import zlib from "node:zlib";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8930";
const out = fs.mkdtempSync(path.join(os.tmpdir(), "binam_ui_vivo_"));

process.on("unhandledRejection", (e) => { if (!/TargetClosed/.test(String(e))) { console.log("FAIL " + e); process.exitCode = 1; } });
const b = await chromium.launch({ channel: "msedge", headless: true });
const errors = [];
const watch = (p, tag) => {
  p.on("pageerror", (e) => errors.push(tag + ": " + e.message));
  p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(tag + ": " + m.text()));
  return p;
};
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };

const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 }, acceptDownloads: true });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const app = watch(await ctx.newPage(), "app");
await app.goto(url); await app.waitForSelector("#menutabs .mt");
await app.evaluate(() => api("POST", "/api/import/sample", ""));
await app.reload(); await app.waitForSelector("#menutabs .mt"); await app.waitForTimeout(800);

const PASS = "clave de prueba: tres gatos rojos";
/* descifrado escrito aparte de web/vivo/cifrado.js: comprueba el formato publicado */
async function open(box, password = PASS) {
  const { subtle } = globalThis.crypto, b64 = (s) => Buffer.from(s, "base64");
  const base = await subtle.importKey("raw", Buffer.from(password.normalize("NFKC")), "PBKDF2", false, ["deriveKey"]);
  const key = await subtle.deriveKey({ name: "PBKDF2", hash: "SHA-256", salt: b64(box.salt), iterations: box.iter }, base, { name: "AES-GCM", length: 256 }, false, ["decrypt"]);
  const aad = Buffer.from(JSON.stringify([box.binam, box.v, box.kdf, box.iter, box.cipher, box.salt, box.iv]));
  return Buffer.from(await subtle.decrypt({ name: "AES-GCM", iv: b64(box.iv), additionalData: aad }, key, b64(box.ct))).toString("utf8");
}

/* ---------- el sitio: se sirve desde memoria con la CSP puesta; cualquier otra petición es un fallo ---------- */
async function build(options = {}) {
  const site = await app.evaluate(async ([o, password]) => {
    const { sellar, ...r } = await VIVO.sitio(o);
    return { ...r, archivos: await sellar(password) };
  }, [options, PASS]);
  return { ...site, plain: await open(JSON.parse(fileOf(site, "data.json"))) };
}
const TYPES = { html: "text/html; charset=utf-8", js: "text/javascript; charset=utf-8", css: "text/css; charset=utf-8", json: "application/json" };
const fileOf = (site, name) => site.archivos.find((a) => a.name === name)?.data;
const outside = [];
async function view(files, { init, office, password = PASS } = {}) {
  const context = await b.newContext({ viewport: { width: 1600, height: 1000 }, bypassCSP: false });
  const page = watch(await context.newPage(), "visor");
  await context.route("**/*", (route) => {
    const u = new URL(route.request().url()), name = u.pathname.slice(1) || "index.html";
    if (office && u.host === "appsforoffice.microsoft.com") return route.fulfill({ contentType: TYPES.js, body: office });
    if (u.host !== "vivo.test" || !(name in files)) { outside.push(u.href); return route.abort(); }
    return route.fulfill({ contentType: TYPES[name.split(".").pop()], body: files[name] });
  });
  if (init) await page.addInitScript(init.fn, init.arg);
  await page.goto("https://vivo.test/"); // crypto.subtle exige un contexto seguro
  await page.waitForFunction(() => window.__viewer?.done || document.getElementById("vivo-msg") || document.getElementById("vivo-clave"));
  if (password && (await page.locator("#vivo-clave").count())) {
    await page.fill("#vivo-password", password);
    await page.click("#vivo-abrir");
  }
  if (password) await page.waitForFunction(() => window.__viewer?.done || document.getElementById("vivo-msg"));
  return { page, context };
}
const asFiles = (site) => Object.fromEntries(site.archivos.map((a) => [a.name, a.data]));

/* texto de cada objeto visual que no es un segmentador ni una imagen */
const figures = (p) => p.evaluate(() => Object.fromEntries(page().visuals.filter((v) => !["slicer", "map", "textbox"].includes(v.type) && !v.vivoStill)
  .map((v) => [v.id, (document.querySelector(`#canvas .visual[data-id="${v.id}"] .vb`)?.innerText || "").replace(/\s+/g, " ").trim()])));
const MARKS = ".vb .mk, .vb tbody tr, .vb .mrc-card, .vb td.mlab, .sl-items label:not(.all), .tiles .tile";
const tap = (p, id, i) => p.evaluate(([id, i, sel]) => {
  const el = document.querySelectorAll(`#canvas .visual[data-id="${id}"] :is(${sel})`)[i];
  if (!el) return false;
  (el.querySelector("input") || el).dispatchEvent(new MouseEvent("click", { bubbles: true }));
  return true;
}, [id, i, MARKS]);

const site = await build();
check(site.paginas >= 2 && site.estados > 50, `foto: ${site.paginas} páginas y ${site.estados} selecciones`);
check(["index.html", "data.json", "app.js", "viz.js", "charts.js", "vivo/viewer.js", "style.css"].every((n) => fileOf(site, n)), "sitio: están la página, los dibujantes y los datos");
check(!/office\.js|appsforoffice/.test(fileOf(site, "index.html")) && /connect-src 'self'/.test(fileOf(site, "index.html")), "la página web no carga office.js y su CSP no deja salir");
check(site.avisos.some((a) => /imagen/.test(a)), "avisa de lo que queda como imagen (mapa)");
const data = JSON.parse(site.plain);
check(!/"(expression|queries|roles|relationships)":/.test(site.plain), "data.json no lleva expresiones, consultas, roles ni relaciones");
const box = JSON.parse(fileOf(site, "data.json"));
check(box.binam === "cifrado" && box.iter >= 600000 && Object.keys(box).join() === "binam,v,kdf,iter,cipher,salt,iv,ct", "data.json solo lleva los parámetros y el texto cifrado");

/* contraseña mala, texto alterado, parámetros fuera de rango y datos en claro: nada del informe */
const locked = await view(asFiles(site), { password: "" });
await locked.page.fill("#vivo-password", "no es la clave buena");
await locked.page.click("#vivo-abrir");
await locked.page.waitForFunction(() => /incorrecta|Wrong/.test(document.getElementById("vivo-error").textContent));
check(!(await locked.page.locator("#canvas .visual").count()), "contraseña incorrecta: error claro y nada dibujado");
await locked.page.fill("#vivo-password", PASS);
await locked.page.press("#vivo-password", "Enter");
await locked.page.waitForFunction(() => window.__viewer?.done);
check(await locked.page.evaluate((key) => !JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.cookie]).includes(key) && !location.href.includes(key), PASS), "al reintentar abre y la contraseña no queda en el navegador");
await locked.context.close();
const altered = await view({ ...asFiles(site), "data.json": JSON.stringify({ ...box, ct: (box.ct[0] === "A" ? "B" : "A") + box.ct.slice(1) }) }, { password: "" });
await altered.page.fill("#vivo-password", PASS);
await altered.page.click("#vivo-abrir");
await altered.page.waitForFunction(() => /alterado|altered/.test(document.getElementById("vivo-error").textContent));
check(!(await altered.page.locator("#canvas .visual").count()), "datos manipulados: no se abren");
await altered.context.close();
for (const [name, body, text] of [["parámetros fuera de rango", JSON.stringify({ ...box, iter: 1 }), /válido|valid/], ["datos en claro", site.plain, /ningún informe|does not contain/]]) {
  const v = await view({ ...asFiles(site), "data.json": body });
  check(text.test(await v.page.locator("#vivo-msg").innerText()), name + ": el visor los rechaza");
  await v.context.close();
}

const web = await view(asFiles(site));
const appReset = async () => {
  await app.evaluate(() => { S.cross = null; for (const v of page().visuals) if (v.type === "slicer") { v.selected = []; v.range = null; } renderCanvas(); });
  await app.waitForTimeout(500);
};
const webReset = () => web.page.evaluate(async () => { await window.__viewer.setPage(S.page); });
let compared = 0, different = [], changed = 0;
for (let pi = 0; pi < data.report.pages.length; pi++) {
  await app.evaluate((i) => { S.page = i; S.sel = S.cross = null; renderAll(); }, pi);
  await app.waitForTimeout(1500);
  await web.page.evaluate((i) => window.__viewer.setPage(i), pi);
  const before = await figures(web.page), now = await figures(app);
  for (const id of Object.keys(before)) if (before[id] !== now[id]) different.push(`base ${id}: «${before[id]}» ≠ «${now[id]}»`);
  compared++;
  for (const v of data.report.pages[pi].visuals.filter((v) => !v.vivoStill && !v.hidden)) {
    if (!(await tap(web.page, v.id, 0))) continue;
    await web.page.evaluate(() => window.__viewer.settle());
    await tap(app, v.id, 0); await app.waitForTimeout(700);
    const a = await figures(app), w = await figures(web.page);
    for (const id of Object.keys(w)) if (w[id] !== a[id]) different.push(`${v.type} ${v.id} → ${id}: «${w[id].slice(0, 80)}» ≠ «${(a[id] || "").slice(0, 80)}»`);
    if (Object.keys(w).some((id) => w[id] !== before[id])) changed++;
    compared++;
    await appReset(); await webReset();
  }
}
different.slice(0, 5).forEach((d) => console.log("  " + d));
check(compared > 25 && !different.length, `mismas cifras que la app en ${compared} selecciones (${different.length} diferencias)`);
check(changed > 15, `al tocar un dato cambian los demás (${changed} selecciones con cambios)`);

/* todas las marcas de todas las páginas: ninguna pide algo que no se guardó */
const all = await web.page.evaluate(async (sel) => {
  let taps = 0; const bad = [];
  for (let pi = 0; pi < S.report.pages.length; pi++) {
    await window.__viewer.setPage(pi);
    for (const v of page().visuals) for (let i = 0; i < 80; i++) {
      const el = document.querySelectorAll(`#canvas .visual[data-id="${v.id}"] :is(${sel})`)[i];
      if (!el) break;
      document.getElementById("toast").textContent = "";
      (el.querySelector("input") || el).dispatchEvent(new MouseEvent("click", { bubbles: true }));
      await window.__viewer.settle(); taps++;
      const err = document.querySelector("#canvas .err")?.textContent || document.getElementById("toast").textContent;
      if (err) bad.push(`${v.type} ${i}: ${err}`);
      await window.__viewer.setPage(pi);
    }
  }
  return { taps, bad };
}, MARKS);
all.bad.slice(0, 5).forEach((d) => console.log("  " + d));
check(all.taps > 80 && !all.bad.length, `${all.taps} toques sin datos que falten (${all.bad.length})`);
await web.page.evaluate(() => window.__viewer.setPage(0));
await web.page.screenshot({ path: path.join(out, "web.png") });
await web.context.close();

/* la portada con caducidad que escribe el servidor al publicar (src/sitio/index.html) envolviendo el visor real */
const timed = (deadline) => ({ ...asFiles(site), "index.html": fs.readFileSync(new URL("../src/sitio/index.html", import.meta.url), "utf8")
  .replace("__DEADLINE__", String(deadline)).replace("__REPORT__", Buffer.from(fileOf(site, "index.html")).toString("base64")) });
const alive = await view(timed(Math.floor(Date.now() / 1000) + 3600));
check(Object.values(await figures(alive.page)).some(Boolean), "con caducidad futura el visor real se dibuja");
await alive.context.close();
const gone = await b.newPage();
await gone.setContent(timed(1)["index.html"]);
await gone.waitForFunction(() => /caducó/.test(document.body?.textContent || ""));
check(!(await gone.content()).includes("data.json"), "vencido: solo el aviso, sin el visor");
await gone.close();

/* ---------- PowerPoint: diálogo y los tres modos ---------- */
async function exportAs(mode, name = mode) {
  await app.evaluate(() => ACT.pptx());
  await app.check("#pp-" + mode);
  const [d] = await Promise.all([app.waitForEvent("download", { timeout: 180000 }), app.click("#pp-ok")]);
  const file = path.join(out, name + ".pptx");
  await d.saveAs(file);
  const warnings = await app.locator("#pp-warn li").allInnerTexts();
  await app.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()));
  return { file, warnings };
}
const unzip = (buf) => { // lector del zip que escribe export.js
  const files = new Map();
  for (let at = 0; buf.readUInt32LE(at) === 0x04034b50; ) {
    const size = buf.readUInt32LE(at + 18), nameLen = buf.readUInt16LE(at + 26), start = at + 30 + nameLen + buf.readUInt16LE(at + 28), raw = buf.subarray(start, start + size);
    files.set(buf.toString("utf8", at + 30, at + 30 + nameLen), buf.readUInt16LE(at + 8) === 8 ? zlib.inflateRawSync(raw) : raw);
    at = start + size;
  }
  return files;
};
const VALIDATE = `
import sys, zipfile, posixpath
from xml.dom import minidom
z = zipfile.ZipFile(sys.argv[1]); names = set(z.namelist()); bad = []
assert z.testzip() is None
docs = {n: minidom.parseString(z.read(n)) for n in names if n.endswith((".xml", ".rels"))}
ct = docs["[Content_Types].xml"]
defaults = {e.getAttribute("Extension") for e in ct.getElementsByTagName("Default")}
overrides = {e.getAttribute("PartName")[1:] for e in ct.getElementsByTagName("Override")}
bad += ["sin tipo: " + n for n in names if n not in overrides and n.rsplit(".", 1)[-1] not in defaults]
bad += ["tipo sin parte: " + n for n in overrides - names]
for n, d in docs.items():
    if not n.endswith(".rels"): continue
    source = posixpath.join(posixpath.dirname(posixpath.dirname(n)), posixpath.basename(n)[:-5])
    ids = set()
    for r in d.getElementsByTagName("Relationship"):
        ids.add(r.getAttribute("Id"))
        if r.getAttribute("TargetMode") == "External": continue
        t = posixpath.normpath(posixpath.join(posixpath.dirname(source), r.getAttribute("Target")))
        if t not in names: bad.append(n + " -> " + t)
    if len(ids) != len(d.getElementsByTagName("Relationship")): bad.append("Id repetido en " + n)
    if source:
        for e in docs[source].getElementsByTagName("*"):
            for a in ("r:id", "r:embed"):
                if e.hasAttribute(a) and e.getAttribute(a) not in ids: bad.append(source + " usa " + e.getAttribute(a))
print("OK" if not bad else bad[:10])
`;
const valid = (file) => { const r = spawnSync("python", ["-I", "-c", VALIDATE, file], { encoding: "utf8" }); return r.stdout.trim() === "OK" ? true : (console.log("  " + r.stdout + r.stderr), false); };
const SOFFICE = "C:\\Program Files\\LibreOffice\\program\\soffice.exe";
function toPdf(file) {
  const dir = path.join(out, "lo");
  const r = spawnSync(SOFFICE, [`-env:UserInstallation=${pathToFileURL(path.join(out, "lo-perfil"))}`, "--headless", "--convert-to", "pdf", "--outdir", dir, file], { timeout: 180000 });
  const pdf = path.join(dir, path.basename(file, ".pptx") + ".pdf");
  return r.status === 0 && fs.existsSync(pdf) ? (fs.readFileSync(pdf, "latin1").match(/\/Type\s*\/Page\b/g) || []).length : 0;
}

await app.evaluate(() => { S.page = 0; S.sel = S.cross = null; renderAll(); }); await app.waitForTimeout(800);
const pages = data.report.pages.length;
const slidesOf = (files) => [...files.keys()].filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n)).map((n) => files.get(n).toString("utf8"));
await app.evaluate(() => ACT.pptx());
check((await app.locator("[data-dlg=pptx] input[name=pp-mode]").count()) === 2 && !(await app.locator("#pp-live").count()), "el diálogo no ofrece datos vivos");
await app.click("#pp-cancel");
await app.addInitScript(() => { window.BINAM_DATOS_VIVOS = true; }); // el código se sigue probando, también tras recargar
await app.evaluate(() => { window.BINAM_DATOS_VIVOS = true; ACT.pptx(); });
check((await app.locator("[data-dlg=pptx] input[name=pp-mode]").count()) === 3 && await app.isChecked("#pp-static"), "el diálogo ofrece los tres modos, con las imágenes por defecto");
await app.click("#pp-cancel");

const still = await exportAs("static");
check(slidesOf(unzip(fs.readFileSync(still.file))).length === pages && valid(still.file), "estáticas: una diapositiva por página, paquete válido");

const click = await exportAs("click");
const cf = unzip(fs.readFileSync(click.file)), cs = slidesOf(cf), hidden = cs.filter((x) => x.includes('show="0"')).length;
check(valid(click.file), "interactivo: XML, relaciones y tipos de contenido válidos");
check(cs.length - hidden === pages && hidden > 30, `interactivo: ${pages} visibles y ${hidden} ocultas`);
const mb = fs.statSync(click.file).size / 1e6;
check(mb < 40, `interactivo: ${mb.toFixed(1)} MB`);
console.log("  avisos:", JSON.stringify(click.warnings));
console.log("  zonas:", cs.join("").split("hlinksldjump").length - 1, "polígonos:", cs.join("").split("<a:custGeom>").length - 1);
check(cs.every((x) => !x.includes("webextension")) && cs.some((x) => x.includes("<a:custGeom>")) && cs.join("").split("hlinksldjump").length > 200, "interactivo: zonas con hipervínculo (sectores como polígonos), sin complementos");

/* las zonas se miden en el lienzo: la imagen interactiva tiene que estar dibujada igual que la estática (misma posición) */
const SAME = `
import sys, io, zipfile
from PIL import Image, ImageChops, ImageStat
def first(f):
    z = zipfile.ZipFile(f)
    return Image.open(io.BytesIO(z.read(next(n for n in z.namelist() if n.startswith("ppt/media/image1."))))).convert("L").resize((640, 360))
print(ImageStat.Stat(ImageChops.difference(first(sys.argv[1]), first(sys.argv[2]))).mean[0])
`;
const diff = spawnSync("python", ["-I", "-c", SAME, still.file, click.file], { encoding: "utf8" });
if (diff.status === 0) check(+diff.stdout < 3, `interactivo: las zonas coinciden con lo que se ve (diferencia media ${(+diff.stdout).toFixed(2)})`);
else console.log("SKIP Pillow no está instalado");

const live = await exportAs("live");
const lf = unzip(fs.readFileSync(live.file));
check(valid(live.file), "datos vivos: XML, relaciones y tipos de contenido válidos");
const parts = [...lf.keys()].filter((n) => /^ppt\/webextensions\/webextension\d+\.xml$/.test(n)).sort();
const first = lf.get("ppt/slides/slide1.xml").toString("utf8");
check(parts.length === pages && first.includes('Requires="we pca"') && first.includes("<mc:Fallback><p:pic>") && first.includes("hlinksldjump"), "datos vivos: un complemento por página, con imagen y zonas de reserva");

if (fs.existsSync(SOFFICE)) for (const [name, r] of [["estáticas", still], ["interactivo", click], ["datos vivos", live]]) {
  const n = toPdf(r.file);
  check(n >= pages, `LibreOffice abre el .pptx de ${name} y lo convierte a PDF (${n} páginas)`);
} else console.log("SKIP LibreOffice no está instalado");

/* el complemento, con un Office simulado que entrega lo que va dentro del archivo */
const value = /name="binamData" value="([^"]*)"/.exec(lf.get(parts[0]).toString("utf8"))[1]
  .replace(/&quot;/g, '"').replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
const shell = await app.evaluate(async () => VIVOLIB.shell(await (await fetch("/index.html")).text(), { addin: true }));
check(shell.includes("https://appsforoffice.microsoft.com/lib/1/hosted/office.js") && shell.includes("connect-src 'none'"), "la página del complemento carga office.js y no permite conexiones");
const stub = `window.Office = { onReady: (f) => f(), context: { document: { settings: { get: (k) => k === "binamData" ? ${value.replace(/</g, "\\u003c")} : null } } } };`;
const inside = JSON.parse(value);
check(inside.v === 1 && inside.report.pages.length === 1 && inside.states.length > 20 && Object.keys(inside.cache).length > 20 && parts.every((n) => lf.get(n).toString("utf8").includes('name="binamData"')), `datos vivos: el .pptx lleva el complemento y sus datos (${inside.states.length} selecciones en la primera página, ${(fs.statSync(live.file).size / 1e6).toFixed(1)} MB)`);
const addin = await view({ ...asFiles(site), "index.html": shell, "data.json": "{}" }, { office: stub });
const card0 = await figures(addin.page);
const bar = JSON.parse(value).report.pages[0].visuals.find((v) => v.type === "bar");
await tap(addin.page, bar.id, 1); await addin.page.evaluate(() => window.__viewer.settle());
const card1 = await figures(addin.page);
check(Object.keys(card0).some((id) => card0[id] !== card1[id]) && !(await addin.page.locator("#canvas .err").count()), "complemento: filtra con los datos que lleva el .pptx");
await addin.context.close();

/* ---------- rol activo ---------- */
const geo = await app.evaluate(() => S.model.tables.find((t) => t.columns.some((c) => c.name === "Pais")).name);
await app.evaluate(async (t) => { await api("POST", "/api/roles", { name: "Solo Chile", filters: { [t]: `'${t}'[Pais] = "Chile"` } }); S.model = await api("GET", "/api/model"); }, geo);
const role = await build({ roles: ["Solo Chile"] });
const rd = role.plain;
check(rd.includes('"Chile"') && !rd.includes('"Argentina"') && !/"as":|"user":/.test(rd), "con rol: solo viajan los datos que ve el rol");
await app.evaluate(() => api("DELETE", "/api/roles?name=Solo%20Chile"));

/* ---------- datos hostiles y columnas sin usar ---------- */
const EVIL = '<img src=x onerror=window.__pwned=1>', SCRIPT = "</script><script>window.__pwned=1</script>";
await app.evaluate(async ([EVIL, SCRIPT]) => {
  S.model = await api("POST", "/api/import/csv?name=" + encodeURIComponent("Hostil") + "&culture=es-ES", `"${EVIL}",Importe,Secreto\n"${SCRIPT}",5,NOVIAJA123\n"a&b""c",7,NOVIAJA123\n`);
  S.report = await api("GET", "/api/report");
  const t = S.model.tables.at(-1).name, g = { table: t, column: EVIL }, sum = { type: "column", table: t, column: "Importe", agg: "SUM" };
  const v = (id, type, x, y, extra) => ({ id, type, x, y, w: 6, h: 6, format: {}, fields: { groups: [g], values: [sum] }, ...extra });
  S.report.pages = [{ id: "h", name: EVIL, visuals: [
    v("t", "table", 0, 0), v("c", "column", 6, 0),
    v("r", "rvis", 12, 0, { script: "system('calc') # NOVIAJA123" }),
    v("u", "button", 0, 7, { fields: {}, action: { type: "url", target: "https://malo.example/" } }),
  ] }, { id: "o", name: "Oculta", hidden: true, visuals: [v("o1", "table", 0, 0)] }];
  S.report.title = SCRIPT; S.page = 0; S.sel = S.cross = null; renderAll();
}, [EVIL, SCRIPT]);
await app.waitForTimeout(1000);
const evil = await build();
const ed = evil.plain;
check(!ed.includes("NOVIAJA123") && !ed.includes("Secreto"), "no viajan columnas sin usar ni el código de los scripts");
check(!ed.includes("malo.example") && !ed.includes('"Oculta"'), "no viajan enlaces externos ni páginas ocultas");
const hostile = JSON.parse(ed);
hostile.report.pages[0].visuals.push({ id: "x", type: "custom:evil", x: 0, y: 14, w: 4, h: 4, fields: {} }, { id: "y", type: "pyvis", x: 4, y: 14, w: 4, h: 4, script: "x", fields: {} });
hostile.still = { ...hostile.still, x: "data:text/html,<script>window.__pwned=1</script>", y: 'x" onerror="window.__pwned=1' };
const hostileBox = await app.evaluate(([text, key]) => CIFRADO.sellar(text, key).then(JSON.stringify), [JSON.stringify(hostile), PASS]);
const bad = await view({ ...asFiles(evil), "data.json": hostileBox });
const probe = () => bad.page.evaluate(() => ({ pwned: !!window.__pwned, img: document.querySelectorAll('#canvas img:not([src^="data:image/png;base64,"]), iframe, #canvas a[href]').length, text: document.getElementById("canvas").innerText }));
let state = await probe();
if (!(state.img === 0 && state.text.includes("window.__pwned=1</script>"))) console.log("  ", JSON.stringify(state).slice(0, 600));
check(!state.pwned && state.img === 0 && state.text.includes("window.__pwned=1</script>"), "nombres y celdas con HTML o script se ven como texto y no se ejecutan");
await tap(bad.page, "c", 0); await bad.page.evaluate(() => window.__viewer.settle());
state = await probe();
check(!state.pwned && !(await bad.page.locator("#canvas .err").count()), "filtrar por un valor hostil funciona y no ejecuta nada");
await bad.context.close();
const hp = await exportAs("live", "hostil");
check(valid(hp.file) && hp.warnings.some((w) => /imagen/.test(w)), "datos vivos con nombres hostiles: paquete válido y el diálogo avisa de las imágenes");

/* ---------- privacidad: lo que el visor no usa no viaja, y se avisa de qué filas van ---------- */
await app.evaluate(() => api("POST", "/api/import/sample", ""));
await app.reload(); await app.waitForSelector("#menutabs .mt"); await app.waitForTimeout(1500);
await app.evaluate(async () => {
  const t = S.model.tables.find((x) => x.columns.some((c) => c.name === "Pais")).name, m = S.model.measures[0].name;
  await api("POST", "/api/roles", { name: "Solo Chile", filters: { [t]: `'${t}'[Pais] = "Chile"` } });
  S.model = await api("GET", "/api/model");
  S.model.sensitive = [`${t}[Pais]`.toLowerCase()];
  S.model.meta.measures = { ...S.model.meta.measures, [m]: { desc: "NOVIAJA-desc", extra: { kpi: { targetExpression: "NOVIAJA-kpi" } } } };
  S.report.meta = { customVisuals: { h: { data: "NOVIAJA-visual" } } };
  S.report.pbi = { ...S.report.pbi, customResources: { a: "NOVIAJA-recurso" }, extra: "NOVIAJA-extra", resources: { "NOVIAJA-sin-usar.png": "AAAA" }, legacyLayout: { positions: { "NOVIAJA-oculto": [] } } };
  S.report.hiddenFields = ["NOVIAJA.campo"];
  S.report.pages[0].pbi = { filterConfigExtra: "NOVIAJA-extrafiltro", unmapped: [{ raw: "NOVIAJA-literal" }] };
  S.report.pages[0].visuals.find((v) => v.type === "card").fields.values = [{ name: m, type: "measure" }];
});
const priv = await build();
const pd = priv.plain;
check(!pd.includes("NOVIAJA"), "no viajan descripciones, KPI, filtros crudos, campos ocultos, visuales propios ni imágenes sin usar " + (pd.match(/NOVIAJA[-a-z.]*/g) || []).join(" "));
check(priv.avisos.some((a) => /TODAS las filas/.test(a)), "avisa: hay roles y ninguno activo, viajan todas las filas");
check(priv.avisos.some((a) => /sensibles.*\[Pais\]/.test(a)), "avisa de las columnas sensibles que viajan");
await app.evaluate(() => { S.viewAs = { roles: ["Solo Chile"], user: "" }; });
check((await build()).avisos.some((a) => /Solo Chile/.test(a)), "avisa del rol que se aplica");
await app.evaluate(async () => { S.viewAs = null; await api("DELETE", "/api/roles?name=Solo%20Chile"); });

/* ---------- cifrado: nada del informe en claro en data.json, ZIP ni .pptx protegido ---------- */
await app.evaluate(async () => {
  S.model = await api("POST", "/api/import/csv?name=MARCAtabla&culture=es-ES", "MARCAcol,MARCAimporte\nMARCAvalor1,5\nMARCAvalor2,7\n");
  S.report = await api("GET", "/api/report");
  const t = S.model.tables.at(-1).name, g = { table: t, column: "MARCAcol" }, sum = { type: "column", table: t, column: "MARCAimporte", agg: "SUM" };
  const v = (id, type, x) => ({ id, type, x, y: 0, w: 8, h: 8, format: {}, fields: { groups: [g], values: [sum] } });
  S.report.pages = [{ id: "a", name: "MARCApagina", visuals: [v("t", "table", 0), v("c", "column", 8)] }, { id: "b", name: "MARCAotra", visuals: [v("u", "table", 0)] }];
  S.report.title = "MARCAtitulo"; S.page = 0; S.sel = S.cross = null; renderAll();
});
await app.waitForTimeout(1000);
const marked = await build();
const leaks = (files) => [...files].filter(([, body]) => Buffer.from(body).includes("MARCA")).map(([name]) => name);
check(marked.plain.includes("MARCAvalor1") && !leaks(Object.entries(asFiles(marked))).length, "sitio: ningún texto del informe en claro");
const zip = (files) => app.evaluate(async (archivos) => {
  const b64 = (text) => { const u = new TextEncoder().encode(text); let s = ""; for (let i = 0; i < u.length; i += 8192) s += String.fromCharCode(...u.subarray(i, i + 8192)); return btoa(s); };
  const r = await fetch("/api/sitio/zip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ serial: S.serial, archivos: archivos.map((a) => ({ name: a.name, data: b64(a.data) })) }) });
  return { status: r.status, bytes: r.ok ? Array.from(new Uint8Array(await r.arrayBuffer())) : [] };
}, files);
const zipped = await zip(marked.archivos);
const zfiles = zipped.status === 200 ? unzip(Buffer.from(zipped.bytes)) : new Map();
check(zfiles.size === marked.archivos.length && !leaks(zfiles).length, `ZIP: se guarda cifrado y sin texto del informe (${zipped.status})`);
const swap = (name, data) => marked.archivos.map((a) => (a.name === name ? { name, data } : a));
check((await zip(swap("data.json", marked.plain))).status === 400 && (await zip([...marked.archivos, { name: "datos.csv", data: "MARCA" }])).status === 400, "el servidor rechaza datos en claro y archivos de más");

await app.evaluate(() => ACT.pptx());
const offered = [];
for (const mode of ["static", "click", "live"]) { await app.check("#pp-" + mode); offered.push(await app.locator("#pp-cifrar").isVisible()); }
check(offered.join() === "false,false,true" && !(await app.isChecked("#pp-cifrar")) && await app.locator("#pp-legible").isVisible(), "solo datos vivos ofrece contraseña, apagada y con aviso de que viajan legibles");
await app.check("#pp-cifrar");
const secret = "Nube-Faro-Bosque-73";
await app.check("#clave-manual");
await app.fill("#clave-propia", secret);
await app.fill("#clave-repetir", secret);
const [download] = await Promise.all([app.waitForEvent("download", { timeout: 180000 }), app.click("#pp-ok")]);
const lockedFile = path.join(out, "protegido.pptx");
await download.saveAs(lockedFile);
await app.waitForSelector("#pp-ok", { state: "detached" });
check(await app.inputValue("#clave-propia") === "" && await app.inputValue("#clave-repetir") === "", "PowerPoint limpia los campos manuales al terminar");
await app.evaluate(() => document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()));
const pf = unzip(fs.readFileSync(lockedFile)), ps = slidesOf(pf), all_ = [...pf.values()].join("\n");
check(valid(lockedFile) && !leaks(pf).length && !all_.includes(secret), "pptx protegido: paquete válido, sin texto del informe ni la contraseña");
check(ps.length === 2 && !/show="0"|hlinksldjump/.test(ps.join("")), "pptx protegido: una diapositiva por página, sin estados ocultos ni zonas");
const boxes = [...pf.keys()].filter((n) => /^ppt\/webextensions\/webextension\d+\.xml$/.test(n)).sort()
  .map((n) => /name="binamData" value="([^"]*)"/.exec(pf.get(n).toString("utf8"))[1].replace(/&quot;/g, '"').replace(/&amp;/g, "&"));
const opened = JSON.parse(await open(JSON.parse(boxes[0]), secret));
check(boxes.length === 2 && opened.report.pages[0].name === "MARCApagina" && JSON.parse(boxes[0]).salt !== JSON.parse(boxes[1]).salt, "pptx protegido: el complemento lleva los datos cifrados, con sal propia en cada página");
const lockedAddin = await view({ ...asFiles(marked), "index.html": shell, "data.json": "{}" },
  { office: `window.Office = { onReady: (f) => f(), context: { document: { settings: { get: () => (${boxes[0].replace(/</g, "\\u003c")}) } } } };`, password: secret });
check(/MARCAvalor1/.test(await lockedAddin.page.locator("#canvas").innerText()), "complemento protegido: pide la contraseña y muestra los datos");
await lockedAddin.context.close();

check(!outside.length, "ninguna petición de red fuera del sitio" + (outside.length ? ": " + outside.slice(0, 3).join(", ") : ""));
check(!errors.length, "sin errores de consola" + (errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""));
if (process.argv[3]) for (const f of fs.readdirSync(out)) if (/\.(pptx|png)$/.test(f)) fs.copyFileSync(path.join(out, f), path.join(process.argv[3], "vivo_" + f));
await b.close();
console.log(`${pass} passed, ${fail} failed`);
