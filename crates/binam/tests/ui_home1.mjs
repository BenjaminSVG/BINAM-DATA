// Inicio (1): cuadro de texto y estados de Cortar/Copiar/Pegar.  node ui_home1.mjs <url>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://localhost:8805";
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
// The sanitizer check below feeds hostile markup (<img onerror=...>) on purpose; the CSP reports that the inline handler was blocked, which is the protection working, not a defect.
p.on("console", (m) => m.type() === "error" && !/Executing inline event handler violates the following Content Security Policy/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("dialog", (d) => d.accept(d.type() === "prompt" ? "https://example.com/x" : undefined));
await (await import("./aceptar.mjs")).aceptar(p, "https://example.com/x");
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const wait = (ms = 400) => p.waitForTimeout(ms);
const nvis = () => p.evaluate(() => page().visuals.length);
const st = (a) => p.evaluate((a) => { const e = document.querySelector(`#ribbon .rbtn[data-act="${a}"]`); return e ? (e.getAttribute("aria-disabled") === "true" ? "off" : "on") : "none"; }, a);
const tbs = () => p.evaluate(() => page().visuals.filter((v) => v.type === "textbox"));
const fresh = async () => {
  await p.goto(url); await p.waitForSelector("#menutabs .mt");
  await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 }); await wait(800);
  await p.click('#menutabs [data-tab="Inicio"]');
};
await fresh();

/* ---- estados del portapapeles ---- */
await p.evaluate(() => { IX.select([]); deselect(); }); await wait(200);
check((await st("cut")) === "off" && (await st("copy")) === "off", "sin selección: Cortar y Copiar desactivados");
check((await st("paste")) === "off", "portapapeles vacío: Pegar desactivado");
const n0 = await nvis();
await p.locator(".visual").first().click({ position: { x: 30, y: 30 } }); await wait(300);
check((await st("cut")) === "on" && (await st("copy")) === "on", "visual seleccionado: Cortar y Copiar activados");
check((await st("paste")) === "off", "seleccionado pero portapapeles vacío: Pegar sigue desactivado");
await p.click('#ribbon .rbtn[data-act="copy"]'); await wait(300);
check((await st("paste")) === "on", "tras Copiar: Pegar activado");
await p.click('#ribbon .rbtn[data-act="paste"]'); await wait(400);
check((await nvis()) === n0 + 1, "Pegar añade un visual");
await p.click('#ribbon .rbtn[data-act="cut"]'); await wait(400);
check((await nvis()) === n0, "Cortar quita el visual seleccionado");
check((await st("cut")) === "off" && (await st("paste")) === "on", "tras Cortar: nada seleccionado (Cortar off) y Pegar activo");
await p.click('#ribbon .rbtn[data-act="paste"]'); await wait(400);
check((await nvis()) === n0 + 1, "Pegar lo cortado lo recupera");
// atajos
await p.keyboard.press("Control+x"); await wait(300);
check((await nvis()) === n0, "Ctrl+X corta el visual seleccionado");
await p.keyboard.press("Control+v"); await wait(300);
check((await nvis()) === n0 + 1, "Ctrl+V pega");
await p.keyboard.press("Control+c"); await p.keyboard.press("Control+d"); await wait(300);
check((await nvis()) === n0 + 1, "Ctrl+C no cambia el número de visuales y Ctrl+D no duplica");
// vista Tabla: desactivados y sin efecto sobre los visuales ocultos
await p.locator('#leftnav [data-view="data"]').click(); await wait(500); await p.click('#menutabs [data-tab="Inicio"]');
check((await st("cut")) === "off" && (await st("copy")) === "off" && (await st("paste")) === "off", "vista Tabla: Cortar/Copiar/Pegar desactivados");
await p.click('#ribbon .rbtn[data-act="cut"]', { force: true }); await wait(300);
check((await nvis()) === n0 + 1, "vista Tabla: Cortar no borra visuales ocultos");
await p.locator('#leftnav [data-view="report"]').click(); await wait(500); await p.click('#menutabs [data-tab="Inicio"]');
check((await st("paste")) === "on", "al volver al informe Pegar vuelve a estar activo");

/* ---- cuadro de texto ---- */
await fresh();
const m0 = await nvis();
await p.click('#ribbon .rbtn[data-act="textbox"]'); await wait(500);
check(!(await p.locator(".mdl-modal").count()), "Cuadro de texto no abre aviso de 'no implementado'");
check((await nvis()) === m0 + 1 && (await tbs()).length === 1, "Cuadro de texto: se inserta un visual de tipo textbox");
check((await p.locator("#canvas .visual .tbx").count()) === 1, "el cuadro de texto está en el lienzo y es editable");
check(await p.evaluate(() => document.activeElement.classList.contains("tbx")), "queda enfocado para escribir al insertarlo");
check(await p.locator(".tbx-bar").count() === 1, "aparece la barra de formato");
await p.keyboard.type("Hola mundo"); await wait(200);
await p.keyboard.press("Control+a");
await p.click('.tbx-bar [aria-label="Negrita"]'); await p.click('.tbx-bar [aria-label="Subrayado"]'); await p.click('.tbx-bar [aria-label="Cursiva"]');
await p.selectOption('.tbx-bar select[aria-label="Tamaño de fuente"]', "24");
await p.locator('.tbx-bar input[type=color]').fill("#ff0000");
await p.click('.tbx-bar [aria-label="Centrar"]');
await wait(300);
const html = await p.evaluate(() => document.querySelector(".tbx").innerHTML);
check(/<b|font-weight: ?(bold|700)/.test(html), "negrita aplicada: " + html.slice(0, 60));
check(/<i|font-style: ?italic/.test(html), "cursiva aplicada");
check(/<u|underline/.test(html), "subrayado aplicado");
check(/font-size: ?24px/.test(html), "tamaño 24 px aplicado");
check(/color: ?(rgb\(255, ?0, ?0\)|#ff0000)/i.test(html), "color rojo aplicado");
check(/text-align: ?center/.test(html), "alineación centrada aplicada");
// enlace
await p.keyboard.press("Control+a");
await p.click('.tbx-bar [aria-label="Insertar vínculo"]'); await wait(200);
check(await p.locator('.tbx a[href="https://example.com/x"]').count() >= 1, "enlace insertado");
// clic fuera: guarda
await p.mouse.click(5, 500); await wait(1200);
const tb = (await tbs())[0];
check(!!tb && /Hola mundo/.test(tb.html) && /Hola mundo/.test(tb.text || ""), "el texto queda guardado en el visual (html y text)");
check((await p.locator(".tbx-bar").count()) === 0, "la barra de formato se cierra al salir");
const rep = await p.evaluate(async () => (await (await fetch("/api/report")).json()).pages[0].visuals.find((v) => v.type === "textbox"));
check(!!rep && /Hola mundo/.test(rep.html), "el servidor guarda el cuadro de texto en el informe");
// editar con clic
await p.locator("#canvas .visual .tbx").click(); await p.keyboard.press("End"); await p.keyboard.type("!"); await p.mouse.click(5, 500); await wait(1000);
check(/Hola mundo!/.test((await tbs())[0].text), "clic para editar: se puede seguir escribiendo");
// Backspace dentro del cuadro no borra el visual
await p.locator("#canvas .visual .tbx").click(); await p.keyboard.press("End"); await p.keyboard.press("Backspace"); await wait(300);
check((await tbs()).length === 1, "Backspace dentro del texto no borra el visual");
await p.mouse.click(5, 500); await wait(600);
// mover / redimensionar
const pos0 = await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "textbox"); return [v.x, v.y, v.w, v.h]; });
await p.evaluate(() => IX.select([page().visuals.find((x) => x.type === "textbox").id])); await wait(200);
await p.keyboard.press("ArrowRight"); await p.keyboard.press("ArrowRight"); await p.keyboard.press("ArrowDown"); await wait(300);
const pos1 = await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "textbox"); return [v.x, v.y, v.w, v.h]; });
check(pos1[0] !== pos0[0] || pos1[1] !== pos0[1], "se mueve con el teclado");
const hd = p.locator('#canvas .visual:has(.tbx) .vh'); const bb = await hd.boundingBox();
await p.mouse.move(bb.x + 20, bb.y + 4); await p.mouse.down(); await p.mouse.move(bb.x + 120, bb.y + 60, { steps: 5 }); await p.mouse.up(); await wait(400);
const pos2 = await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "textbox"); return [v.x, v.y, v.w, v.h]; });
check(pos2[0] !== pos1[0] || pos2[1] !== pos1[1], "se mueve arrastrando la cabecera");
const rh = await p.locator('#canvas .visual:has(.tbx) .rh[data-h="se"]').boundingBox();
await p.mouse.move(rh.x + 3, rh.y + 3); await p.mouse.down(); await p.mouse.move(rh.x + 120, rh.y + 80, { steps: 5 }); await p.mouse.up(); await wait(400);
const pos3 = await p.evaluate(() => { const v = page().visuals.find((x) => x.type === "textbox"); return [v.x, v.y, v.w, v.h]; });
check(pos3[2] > pos2[2] || pos3[3] > pos2[3], "se redimensiona");
// copiar / pegar el cuadro de texto conserva el contenido
await p.evaluate(() => IX.select([page().visuals.find((x) => x.type === "textbox").id])); await wait(200);
await p.click('#ribbon .rbtn[data-act="copy"]'); await p.click('#ribbon .rbtn[data-act="paste"]'); await wait(500);
const tbs2 = await tbs();
check(tbs2.length === 2 && tbs2[1].html === tbs2[0].html && tbs2[1].id !== tbs2[0].id, "copiar y pegar duplica el cuadro de texto con su contenido");
// formato del panel: sin campos de datos
await p.evaluate(() => IX.select([page().visuals.filter((x) => x.type === "textbox")[1].id])); await wait(300);
check((await p.locator("#vizpane .vgrid").count()) === 0, "el panel de un cuadro de texto no muestra campos/galería de visuales");
// borrar
await p.evaluate(() => { IX.select([page().visuals.filter((x) => x.type === "textbox")[1].id]); }); await p.keyboard.press("Delete"); await wait(400);
check((await tbs()).length === 1, "Supr borra el cuadro de texto seleccionado");
await p.evaluate(() => IX.select([page().visuals.find((x) => x.type === "textbox").id])); await p.click('#ribbon .rbtn[data-act="cut"]'); await wait(300);
check((await tbs()).length === 0, "Cortar también lo quita"); await p.click('#ribbon .rbtn[data-act="paste"]'); await wait(400);
check((await tbs()).length === 1, "y Pegar lo restituye");
// guardar / cargar proyecto
await wait(800);
const proj = await p.evaluate(async () => (await fetch("/api/project")).json());
await p.evaluate(async (j) => { await fetch("/api/project", { method: "POST", body: JSON.stringify(j) }); }, proj);
await p.reload(); await p.waitForSelector("#menutabs .mt"); await wait(1500);
check(await p.evaluate(() => [...document.querySelectorAll("#canvas .visual .tbx")].some((e) => /Hola mundo/.test(e.innerText))), "tras guardar/cargar el proyecto el cuadro de texto conserva texto");
check(await p.evaluate(() => /font-size: ?24px/.test(document.querySelector("#canvas .tbx").innerHTML)), "y su formato");
// PDF
const pdf = await p.evaluate(async () => { const n = await M5.pdf({ noPrint: true }); const t = document.querySelectorAll("#printroot .tbx"); const r = [n, t.length, [...t].some((e) => /Hola mundo/.test(e.innerText))]; M5.endPdf(); return r; });
check(pdf[0] >= 1 && pdf[1] >= 1 && pdf[2], "el PDF incluye el cuadro de texto con su contenido");
// seguridad: el HTML se sanea
check(await p.evaluate(() => IX.sanitize('<img src=x onerror=alert(1)><script>1</script><b onclick="x()">a</b><a href="javascript:alert(1)">l</a>') === "<b>a</b><a>l</a>"), "el contenido se sanea (sin scripts, atributos ni javascript:)");
// Actualizar muestra estado
await p.click('#ribbon .rbtn[data-act="refresh"]'); await wait(150);
check(/Actualiz/.test(await p.evaluate(() => document.body.innerText)), "Actualizar muestra un estado");
// rótulos y barra del cuadro de texto (medido en Desktop 2.159)
check((await p.locator('#ribbon .rbtn[data-act="copy"]').getAttribute("aria-label")) === "Copia", "el rótulo de Copiar es 'Copia'");
check((await p.locator('#ribbon [data-g="Portapapeles"] .rbtn').allInnerTexts()).map((t) => t.trim()).join("|") === "Pegar|Cortar|Copia|Copiar formato", "Portapapeles: Pegar | Cortar | Copia | Copiar formato");
check((await p.locator('#ribbon .rbtn[data-act="paste"] .lb svg').count()) === 0, "Pegar sin menú ni flecha");
await p.evaluate(() => IX.select([page().visuals.find((x) => x.type === "textbox").id])); await p.locator("#canvas .visual .tbx").first().click(); await wait(300);
check((await p.locator('.tbx-bar [aria-label="Valor"]:not([aria-disabled])').count()) === 1 && (await p.locator('.tbx-bar [aria-label="Revisión"][aria-disabled="true"]').count()) === 1, "barra: botón Valor activo y Revisión desactivado");
check((await p.locator('.tbx-bar select[aria-label="Fuente"] option').first().innerText()) === "Segoe UI" && (await p.locator('.tbx-bar select[aria-label="Tamaño de fuente"] option').first().innerText()) === "10,5", "barra: fuente Segoe UI y tamaño 10,5");
await p.mouse.click(5, 500); await wait(300);
check(errors.length === 0, "sin errores de consola" + (errors.length ? ": " + errors[0].slice(0, 120) : ""));
console.log(`\n${pass} PASS, ${fail} FAIL`);
await b.close();
