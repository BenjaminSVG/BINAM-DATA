// Regenera las capturas anotadas de docs/tutorial/img a partir de un binam ya compilado (no compila nada).
// Uso (desde la raíz del repo):
//   BINAM_EXE=ruta/binam.exe PW_FROM=ruta/a/package.json/con/playwright-core node tools/capturas-tutorial.mjs
// Opcionales: TUTORIAL_TMP (carpeta desechable para los ajustes), TUTORIAL_PORT.
// Usa Edge sin ventana, datos inventados (docs/tutorial/datos) y ajustes en una carpeta temporal: no toca los del usuario.
// Las marcas salen de la posición real de cada elemento en el DOM; si la interfaz cambia, el script falla en vez de marcar mal.
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const root = resolve(import.meta.dirname, "..");
const IMG = join(root, "docs/tutorial/img"), DATA = join(root, "docs/tutorial/datos");
const TMP = resolve(process.env.TUTORIAL_TMP || join(tmpdir(), "binam-tutorial"));
const PORT = process.env.TUTORIAL_PORT || "28931", URL = `http://127.0.0.1:${PORT}/`, TOKEN = "tutorial".repeat(5);
if (!process.env.BINAM_EXE) throw new Error("Falta BINAM_EXE");
rmSync(TMP, { recursive: true, force: true }); mkdirSync(TMP, { recursive: true }); mkdirSync(IMG, { recursive: true });

const srv = spawn(process.env.BINAM_EXE, ["--host", "127.0.0.1", "--port", PORT, "--empty"], {
  env: { ...process.env, APPDATA: TMP, LOCALAPPDATA: TMP, BINAM_DATA_DIR: TMP, USERPROFILE: TMP, BINAM_NO_NETWORK: "1", BINAM_LOCALE: "es-ES", BINAM_SESSION_TOKEN: TOKEN },
});
let browser;
try {
  await new Promise((r) => setTimeout(r, 1500));
  if (srv.exitCode !== null) throw new Error("El servidor no arrancó (¿puerto ocupado?)");
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const ctx = await browser.newContext({ viewport: { width: 1500, height: 900 }, locale: "es-ES" });
  await ctx.addCookies([{ name: "binam_session_" + PORT, value: TOKEN, url: URL, httpOnly: true, sameSite: "Strict" }]);
  const p = await ctx.newPage(); p.setDefaultTimeout(10000);
  await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
  await run(p);
} finally { await browser?.close(); srv.kill(); }

// marks: [[locator, lado del número: "t" | "b" | "l" | "r"], ...]; el número es la posición en la lista (= paso del texto).
async function shot(p, name, marks) {
  await p.mouse.move(0, 0); await p.waitForTimeout(900);
  await p.evaluate(() => getSelection().removeAllRanges());
  const boxes = [];
  for (const [i, [loc, side]] of marks.entries()) {
    const b = await loc.boundingBox();
    if (!b || !b.width) throw new Error(`${name}: marca ${i + 1} sin elemento visible`);
    boxes.push({ ...b, side });
  }
  await p.evaluate((boxes) => {
    const NS = "http://www.w3.org/2000/svg", host = document.createElement("div");
    host.id = "tut-marks"; host.popover = "manual";
    host.style.cssText = "position:fixed;inset:0;width:100vw;height:100vh;margin:0;padding:0;border:0;background:none;pointer-events:none;overflow:hidden";
    const svg = document.createElementNS(NS, "svg"); svg.setAttribute("width", innerWidth); svg.setAttribute("height", innerHeight); host.append(svg);
    const add = (tag, a) => { const e = document.createElementNS(NS, tag); for (const k in a) e.setAttribute(k, a[k]); svg.append(e); return e; };
    const C = "#d6006c", R = 15, D = 48;
    boxes.forEach((b, i) => {
      const x = b.x - 3, y = b.y - 3, w = b.width + 6, h = b.height + 6, cx = x + w / 2, cy = y + h / 2;
      const [ex, ey, dx, dy] = { t: [cx, y, 0, -1], b: [cx, y + h, 0, 1], l: [x, cy, -1, 0], r: [x + w, cy, 1, 0] }[b.side];
      const bx = Math.min(innerWidth - R - 2, Math.max(R + 2, ex + dx * D)), by = Math.min(innerHeight - R - 2, Math.max(R + 2, ey + dy * D));
      add("rect", { x, y, width: w, height: h, rx: 5, fill: "none", stroke: "#fff", "stroke-width": 6 });
      add("rect", { x, y, width: w, height: h, rx: 5, fill: "none", stroke: C, "stroke-width": 3 });
      const a = Math.atan2(ey - by, ex - bx), head = (d) => `${ex - 11 * Math.cos(a - d)},${ey - 11 * Math.sin(a - d)}`;
      add("line", { x1: bx, y1: by, x2: ex - 6 * Math.cos(a), y2: ey - 6 * Math.sin(a), stroke: C, "stroke-width": 3 });
      add("polygon", { points: `${ex},${ey} ${head(0.5)} ${head(-0.5)}`, fill: C });
      add("circle", { cx: bx, cy: by, r: R, fill: C, stroke: "#fff", "stroke-width": 2 });
      add("text", { x: bx, y: by + 6, "text-anchor": "middle", fill: "#fff", style: "font:bold 17px Segoe UI,sans-serif" }).textContent = i + 1;
    });
    document.body.append(host); host.showPopover();
  }, boxes);
  await p.screenshot({ path: join(IMG, name + ".png") });
  await p.evaluate(() => document.getElementById("tut-marks").remove());
  console.log("ok", name);
}

async function run(p) {
  const $ = (s) => p.locator(s).filter({ visible: true }).first();
  const txt = (t) => p.getByText(t, { exact: true }).filter({ visible: true }).last();
  const rbtn = (t) => p.locator(".rbtn", { hasText: t }).filter({ visible: true }).first();
  const tab = (t) => $(`#menutabs [data-tab="${t}"]`);
  const view = (v) => $(`#leftnav [data-view="${v}"]`);
  const wait = (ms = 800) => p.waitForTimeout(ms);
  const load = async () => { await p.goto(URL); await p.waitForSelector("#menutabs .mt"); await wait(1200); };
  const reload = async () => { await p.reload(); await p.waitForSelector("#menutabs .mt"); await wait(1500); };
  const pick = async (menuText, file) => {
    await $("[data-act=getdata]").click(); await txt(menuText).click();
    await p.waitForSelector("#gdf-file", { state: "attached" }); await p.setInputFiles("#gdf-file", join(DATA, file));
  };
  const openTable = async (t) => { await p.locator("[data-f]").filter({ visible: true }).first().waitFor({ timeout: 1500 }).catch(() => txt(t).click()); await wait(400); };
  const field = (name) => p.locator(".field", { hasText: name }).filter({ visible: true }).first();


  // ---------- novedades de la 0.1.0 (TUTORIAL_SOLO=novedades) ----------
  async function novedades() {
    await load();
    const theme = $("#ui-theme-button"), radio = (v) => $(`input[name=ui-theme][value=${v}]`);
    await theme.click();
    await shot(p, "01-tema", [[p.locator("#ui-theme-options"), "l"]]);
    await radio("dark").check(); await p.keyboard.press("Escape");
    await p.evaluate(() => ACT.sample()); await p.waitForSelector(".visual .card-val"); await wait(1500);
    await shot(p, "01-oscuro", [[theme, "b"]]);
    await theme.click(); await radio("light").check(); await p.keyboard.press("Escape");

    await $("[data-act=options]").click(); await wait();
    await shot(p, "01-opciones", [[$("#op-ok"), "t"], [p.locator(".md-f button", { hasText: "Cancelar" }), "t"]]);
    await p.keyboard.press("Escape");

    // Excel con dos bloques en una hoja
    await pick("Libro de Excel", "bloques.xlsx"); await $("#gdf-next").click();
    const leaf = (n) => p.locator(`.gdf-leaf[data-item="${n}"]`);
    await leaf("Tabla 2").waitFor(); await leaf("Tabla 1").locator("input").check(); await wait(1200);
    await shot(p, "02-sugeridas", [[p.locator(".gdf-tn", { hasText: "Tablas sugeridas" }), "r"], [leaf("Tabla 1"), "r"], [$("#gdf-load"), "t"]]);
    await reload();

    // SQLite con claves foráneas; la ruta se escribe a mano, así que se usa una copia en TMP.
    copyFileSync(join(DATA, "tienda.db"), join(TMP, "tienda.db"));
    await $("[data-act=getdata]").click(); await txt("Más…").click(); await wait();
    await p.fill("#gd-q", "SQLite"); await p.locator('.gd-it[data-n="SQLite"]').click();
    await p.fill("#gdf-path", join(TMP, "tienda.db")); await p.click("#gdf-next");
    await leaf("pedidos").locator("input").check(); await wait(1200);
    const rel = $("#gdf-related");
    await shot(p, "02-relacionadas-1", [[leaf("pedidos"), "r"], [rel, "r"]]);
    await rel.click(); await p.waitForFunction(() => document.querySelector('.gdf-leaf[data-item="lineas"] input').checked);
    await shot(p, "02-relacionadas-2", [[leaf("clientes"), "r"], [leaf("lineas"), "r"], [$("#gdf-load"), "t"]]);

    // Confirmación antes de perder cambios
    await reload(); await p.evaluate(() => ACT.sample()); await p.waitForSelector(".visual .card-val"); await wait();
    await p.evaluate(() => { S.report.pages.push({ id: "pn", name: "Nueva", visuals: [] }); saveReport(); renderPages(); }); await wait();
    await tab("Archivo").click(); await wait();
    await p.evaluate(() => { ACT.closereport(); }); await $("#close-cancel").waitFor();
    await shot(p, "07-confirmar", [[p.locator("#close-discard").locator("xpath=..").locator("button", { hasText: "Guardar" }).first(), "b"], [$("#close-discard"), "b"], [$("#close-cancel"), "b"]]);
  }

  if (process.env.TUTORIAL_SOLO === "novedades") return novedades();

  // ---------- 01 zonas ----------
  await load();
  await shot(p, "01-zonas", [[$("#menutabs"), "r"], [$("[data-act=getdata]"), "b"], [view("report"), "r"], [$("#zoom"), "t"], [$("#fieldsearch"), "b"], [$(".vi[data-type=column]"), "l"]]);

  // ---------- 02 importar ----------
  await $("[data-act=getdata]").click();
  await shot(p, "02-importar-1", [[$("[data-act=getdata]"), "t"], [txt("Texto o CSV"), "r"]]);
  await txt("Texto o CSV").click(); await p.waitForSelector("#gdf-file", { state: "attached" });
  await shot(p, "02-importar-2", [[$("#gdf-browse"), "r"], [$("#gdf-next"), "t"]]);
  await p.setInputFiles("#gdf-file", join(DATA, "ventas.csv")); await $("#gdf-next").click(); await wait(1500);
  await shot(p, "02-importar-3", [[$("#gdf-del"), "t"], [$("#gdf-load"), "b"]]);
  await $("#gdf-load").click(); await wait(1500);
  await openTable("ventas");
  await shot(p, "02-importar-4", [[field("Importe"), "l"]]);
  await reload();
  // Excel en una sesión aparte del modelo: se cancela al final para no duplicar la tabla.
  await pick("Libro de Excel", "ventas.xlsx"); await $("#gdf-next").click(); await wait(1500);
  const sheet = p.locator(".gdf-tree span").getByText("Ventas", { exact: true }).locator("xpath=..");
  const check = sheet.locator("input[type=checkbox]");
  await (await check.count() ? check.click() : sheet.click()); await wait();
  await shot(p, "02-importar-excel", [[sheet, "r"], [$("#gdf-load"), "b"]]);
  await reload();
  for (const f of ["ciudades.csv", "pedidos-sucios.csv"]) { await pick("Texto o CSV", f); await $("#gdf-next").click(); await wait(1200); await $("#gdf-load").click(); await wait(1500); }

  // ---------- 03 limpiar ----------
  await reload();
  await shot(p, "03-limpiar-1", [[$('[data-act="view:pq"]'), "b"]]);
  await $('[data-act="view:pq"]').click(); await wait(1500);
  const query = $('.pq-item[data-name="pedidos-sucios"]'), th = (i) => p.locator("#view-pq th.pq-th").nth(i);
  const pqtab = (t) => $(`#view-pq .mt[data-tab="${t}"]`), pqb = (l) => $(`#view-pq .rbtn[data-l="${l}"]`);
  const head = (i) => th(i).locator(".ty").first().locator("..");
  await query.click(); await wait();
  await head(1).click(); await pqtab("Transformar").click();
  await shot(p, "03-limpiar-2", [[query, "r"], [head(1), "b"], [pqtab("Transformar"), "t"]]);
  await pqb("Formato").click();
  await shot(p, "03-limpiar-3", [[pqb("Formato"), "l"], [txt("Recortar"), "r"]]);
  await txt("Recortar").click(); await wait();
  await head(2).click(); await pqtab("Transformar").click();
  await shot(p, "03-limpiar-4", [[head(2), "b"], [pqb("Formato"), "l"]]);
  await pqb("Formato").click();
  await shot(p, "03-limpiar-5", [[txt("Poner En Mayúsculas Cada Palabra"), "r"]]);
  await txt("Poner En Mayúsculas Cada Palabra").click(); await wait();
  await head(0).click(); await head(3).click({ modifiers: ["Shift"] }); await pqtab("Inicio").click();
  await shot(p, "03-limpiar-6", [[head(0), "b"], [head(3), "b"]]);
  await pqb("Quitar filas").click();
  await shot(p, "03-limpiar-7", [[pqb("Quitar filas"), "l"], [txt("Quitar duplicados"), "r"]]);
  await txt("Quitar duplicados").click(); await wait(1200);
  const apply = pqb("Cerrar y aplicar");
  await shot(p, "03-limpiar-8", [[p.locator(".pq-step").last(), "l"], [apply, "r"]]);
  await apply.click(); await wait(2000);

  // ---------- 04 relaciones ----------
  await reload();
  await view("model").click(); await wait(1500);
  await shot(p, "04-relacion-1", [[view("model"), "r"], [rbtn("Administrar"), "b"]]);
  await rbtn("Administrar").click();
  await shot(p, "04-relacion-2", [[$("#rel-new"), "b"]]);
  await $("#rel-new").click(); await wait();
  const sel = p.locator(".rd-t"); await sel.nth(0).selectOption("ventas"); await sel.nth(1).selectOption("ciudades"); await wait();
  const col = (side) => p.locator(".rd-p").nth(side).locator(`th[data-c="Ciudad"]`);
  await col(0).click(); await col(1).click(); await wait();
  await shot(p, "04-relacion-3", [[sel.nth(0), "l"], [col(0), "l"], [sel.nth(1), "r"], [col(1), "r"], [$("#rel-ok"), "b"]]);
  await $("#rel-ok").click(); await wait(1500);
  await $("#rel-close").click().catch(() => {}); await wait();
  await shot(p, "04-relacion-4", [[p.locator(".mlines g.rel path.rline").first(), "t"]]);

  // ---------- 05 medida y columna ----------
  await reload();
  await tab("Modelado").click();
  const newM = $("[data-act=newmeasure]");
  await shot(p, "05-medida-1", [[tab("Modelado"), "t"], [newM, "b"]]);
  await newM.click(); await wait();
  await $("#fb-home").selectOption("ventas");
  await $("#fb-name").fill("Total ventas"); await $("#fb-expr").fill("SUM(ventas[Importe])");
  await shot(p, "05-medida-2", [[$("#fb-home"), "b"], [$("#fb-name"), "b"], [$("#fb-expr"), "b"], [$("#fb-ok"), "b"]]);
  await $("#fb-ok").click(); await wait(1500);
  await openTable("ventas");
  await shot(p, "05-medida-3", [[field("Total ventas"), "l"]]);
  await tab("Modelado").click();
  const newC = rbtn("Nueva\ncolumna").or(rbtn("Nueva columna")).first();
  await shot(p, "05-columna-1", [[newC, "b"]]);
  await newC.click(); await wait();
  await $("#fb-home").selectOption("ventas");
  await $("#fb-name").fill("Precio unitario"); await $("#fb-expr").fill("ventas[Importe] / ventas[Unidades]");
  await shot(p, "05-columna-2", [[$("#fb-name"), "b"], [$("#fb-expr"), "b"], [$("#fb-ok"), "b"]]);
  await $("#fb-ok").click(); await wait(1500);
  await view("data").click(); await wait(1200); await txt("ventas").click(); await wait(1200);
  await shot(p, "05-columna-3", [[view("data"), "r"], [p.locator("th", { hasText: "Precio unitario" }).filter({ visible: true }).first(), "b"]]);

  // ---------- 06 gráficos y filtros ----------
  await reload(); await openTable("ventas");
  // Coloca el visual seleccionado arrastrando su esquina y luego su título.
  const place = async (w, h, x, y) => {
    const v = p.locator(".visual.sel"), box = await v.boundingBox(), canvas = { x: box.x, y: box.y };
    await p.mouse.move(box.x + box.width, box.y + box.height); await p.mouse.down(); await p.mouse.move(canvas.x + w, canvas.y + h, { steps: 8 }); await p.mouse.up(); await wait(500);
    if (x || y) { const b = await v.boundingBox(); await p.mouse.move(b.x + 30, b.y + 8); await p.mouse.down(); await p.mouse.move(b.x + 30 + x, b.y + 8 + y, { steps: 8 }); await p.mouse.up(); await wait(500); }
  };
  const blank = async () => { await p.mouse.click(800, 760); await wait(400); };
  const chart = $(".vi[data-type=column]");
  await chart.click(); await wait();
  await field("Ciudad").locator("input.add").check(); await wait(); await field("Importe").locator("input.add").check(); await wait();
  await place(440, 300, 0, 0);
  await shot(p, "06-grafico-1", [[chart, "l"], [field("Ciudad"), "l"], [field("Importe"), "l"], [p.locator(".visual.sel"), "r"]]);
  await blank();
  await $(".vi[data-type=slicer]").click(); await wait(); await field("Producto").locator("input.add").check(); await wait();
  await place(200, 160, 480, 0);
  await shot(p, "06-segmentacion-1", [[$(".vi[data-type=slicer]"), "l"], [field("Producto"), "l"], [p.locator(".visual.sel"), "r"]]);
  const item = p.locator(".visual").getByText("Cuaderno", { exact: true }).first();
  await item.click(); await wait(1200);
  await shot(p, "06-segmentacion-2", [[item, "b"], [p.locator(".visual").first(), "b"]]);
  await item.click(); await wait();
  await p.locator(".visual").first().click({ position: { x: 20, y: 60 } }); await wait();
  await $(".ptab").click(); await wait();
  const card = p.locator(".fp-search").locator("xpath=ancestor::*[3]").getByText("Ciudad", { exact: true }).filter({ visible: true }).first();
  await card.click(); await wait();
  const opt = p.locator("label", { hasText: "Asunción" }).filter({ visible: true }).first();
  await opt.click(); await wait(1500);
  await shot(p, "06-filtro", [[p.locator(".visual").first(), "b"], [card, "l"], [opt, "l"]]);

  // ---------- 07 guardar y abrir ----------
  await tab("Archivo").click();
  await shot(p, "07-guardar-1", [[tab("Archivo"), "t"], [rbtn("Guardar como"), "b"], [rbtn(/^Abrir(…|\.\.\.)$/), "b"]]);
  await rbtn("Guardar como").click(); await wait();
  await $("#sa-name").fill("mi-informe");
  await shot(p, "07-guardar-2", [[$("#sa-name"), "t"], [$("#sa-ok"), "b"]]);
  await shot(p, "08-exportar-pbix", [[$("#sa-pbix"), "b"], [$("#sa-pbit"), "b"], [$("#sa-pbip"), "b"]]);
  await reload();

  // ---------- 08 exportar ----------
  await tab("Archivo").click(); await rbtn("Extensiones de").click();
  await shot(p, "08-exportar-1", [[rbtn("Exportar a"), "b"], [rbtn("Extensiones de"), "t"], [txt("PowerPoint (.pptx)"), "l"]]);
  await reload();
  const first = p.locator(".visual").first();
  await first.click({ position: { x: 20, y: 60 } }); await wait(); await first.hover();
  const more = first.locator("button[data-i=more]");
  await more.click(); await wait();
  await shot(p, "08-exportar-2", [[more, "t"], [txt("Exportar datos"), "r"]]);

  // ---------- 09 actualizar ----------
  await reload();
  const refresh = $("[data-act=refresh]");
  await shot(p, "09-actualizar-1", [[refresh, "b"]]);
  const arrow = async () => { const b = await refresh.boundingBox(); await refresh.click({ position: { x: b.width - 8, y: b.height * 0.68 } }); };
  await arrow(); await wait();
  await shot(p, "09-actualizar-2", [[refresh, "l"], [txt("Programar actualización…"), "r"]]);
  await txt("Programar actualización…").click(); await wait(1200);
  // Solo se abre el cuadro: no se pulsa «Guardar», así que no se registra ninguna tarea en Windows.
  await shot(p, "09-actualizar-3", [[$("#act-tipo"), "t"], [$("#act-hora"), "r"], [$("#act-probar"), "b"], [$("#act-guardar"), "r"]]);

  // ---------- 10 Claude ----------
  await reload();
  const gear = $("[data-act=options]");
  await gear.click(); await $("#ai-cat").click(); await wait();
  const mcp = p.getByText("Permitir que tu IA trabaje en esta ventana (MCP)").filter({ visible: true }).first();
  await mcp.scrollIntoViewIfNeeded();
  await shot(p, "10-claude-1", [[$("#ai-cat"), "l"], [mcp.locator("xpath=.."), "r"]]);
}
