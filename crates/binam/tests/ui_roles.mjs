// Administrar roles / Ver como (medido en Desktop 2.159, notes/12-roles-medido.md): node ui_roles.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787", out = "."] = process.argv.slice(2);
const b = await chromium.launch({ channel: "msedge", headless: true });
const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
await ctx.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch (e) { /* storage blocked */ } });
const p = await ctx.newPage();
const errors = [];
p.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", e.stack); });
p.on("dialog", (d) => d.accept());
await (await import("./aceptar.mjs")).aceptar(p);
const bodies = [];
p.on("request", (r) => { if (r.method() === "POST" && /\/api\/(query|dax)$/.test(r.url())) bodies.push(JSON.parse(r.postData() || "{}")); });
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
const settle = (ms = 500) => p.waitForTimeout(ms);
const cardText = () => p.locator(".visual .card-val").first().innerText();
const model = async () => (await p.request.get(url + "/api/model")).json();

await p.goto(url);
await p.waitForSelector("#menutabs .mt");
await p.click('#menutabs [data-tab="Archivo"]'); await p.click('[data-act="sample"]');
await p.waitForSelector(".visual .card-val", { timeout: 20000 });
const total0 = await cardText();

/* ---- cinta: los dos botones existen y ya no son stubs ---- */
await p.click('#menutabs [data-tab="Modelado"]');
check((await p.locator('#ribbon [data-act="roles"]').count()) === 1 && (await p.locator('#ribbon [data-act="viewas"]').count()) === 1, "Modelado > Seguridad: Administrar roles y Ver como con acción propia");

/* ---- Administrar roles: estructura ---- */
await p.click('#ribbon [data-act="roles"]');
await p.waitForSelector(".rl-dlg");
let t = await p.locator(".rl-dlg").innerText();
check(/Administrar roles de seguridad/.test(t) && /Funciones/.test(t) && /Tablas/.test(t) && /Reglas/.test(t) && /Cree nuevos roles de seguridad/.test(t), "diálogo: título, descripción y columnas Funciones/Tablas/Reglas");
check(!/nube/i.test(t), "sin el mensaje falso de la nube");
check(await p.locator("#rl-save").isDisabled(), "Guardar desactivado sin cambios");
await p.click("#rl-new-role");
await p.waitForSelector(".rl-role.on");
check((await p.locator(".rl-role .rl-ren").inputValue()) === "Sin título", "rol nuevo: «Sin título»");
await p.keyboard.type("Chile"); await p.keyboard.press("Enter"); await settle(200);
check((await p.locator(".rl-role.on .rl-nm").innerText()) === "Chile", "cambiar nombre del rol");
check(!(await p.locator("#rl-save").isDisabled()), "Guardar se activa tras un cambio");

/* ---- editor de reglas visual ---- */
await p.click('.rl-table[data-table="Clientes"]');
check((await p.locator("#rl-switch").innerText()) === "Cambiar al editor DAX", "botón «Cambiar al editor DAX»");
await p.click("#rl-r-new"); await p.waitForSelector(".rl-row"); await settle(300);
check((await p.locator(".rl-row").count()) === 1 && (await p.locator(".rl-mode").innerText()).startsWith("Mostrar datos si") && (await p.locator(".rl-all").inputValue()) === "Todas" && (await p.locator(".rl-mode").innerText()).includes("de estas reglas son verdaderas"), "regla nueva: «Mostrar datos si [Todas] de estas reglas son verdaderas»: " + JSON.stringify(await p.locator(".rl-mode").innerText()) + await p.locator(".rl-row").count());
const ops = await p.locator(".rl-op option").allTextContents();
check(ops.join("|") === "Es Igual A|No Es Igual Que|Es Mayor Que|Es Mayor O Igual Que|Está En Blanco|No Está En Blanco|Es Menor Que|Es Menor O Igual Que|En|No Está En|Está Vacío|No Está Vacío", "12 condiciones en el orden medido: " + ops.join("|"));
check((await p.locator(".rl-gh").innerText()).replace(/\s+/g, " ").trim() === "Columna Condición Valor", "cabecera Columna / Condición / Valor");
await p.selectOption(".rl-col-s", "Pais");
await p.fill(".rl-val", "Chile"); await p.locator(".rl-val").blur(); await settle(400);
await p.click("#rl-switch");
check((await p.inputValue("#rl-dax")) === '[Pais] == "Chile"', "el editor DAX muestra la regla: " + await p.inputValue("#rl-dax"));
check((await p.locator("#rl-switch").innerText()) === "Cambiar al editor predeterminado", "botón «Cambiar al editor predeterminado»");
check((await p.locator(".rl-msg").innerText()).includes("Filtre los datos que puede ver este rol"), "texto de ayuda bajo el editor DAX");
check((await p.locator("#rl-dax-check").getAttribute("title")) === "Comprobar expresión DAX", "botón ✓ «Comprobar expresión DAX»");

/* ---- validar: error de DAX ---- */
await p.fill("#rl-dax", "[Pais] =="); await p.click("#rl-dax-check"); await settle(500);
check((await p.locator(".rl-msg.bad").count()) === 1 && (await p.locator(".rl-role.on .rl-warn").count()) === 1 && (await p.locator(".rl-table.on .rl-warn").count()) === 1, "DAX inválido: caja roja y triángulo en rol y tabla");
await p.click("#rl-save"); await settle(500);
check((await p.locator(".rl-dlg").count()) === 1, "no se guarda con errores");
await p.fill("#rl-dax", '[Pais] == "Chile"'); await p.click("#rl-dax-check"); await settle(500);
check((await p.locator(".rl-msg.bad").count()) === 0 && (await p.locator(".rl-warn").count()) === 0, "DAX válido: sin errores");
await p.fill("#rl-dax", "[NoExiste] = 1"); await p.click("#rl-dax-check"); await settle(500);
check((await p.locator(".rl-msg.bad").count()) === 1, "columna inexistente: error del motor");
await p.fill("#rl-dax", '[Pais] == "Chile"'); await p.click("#rl-dax-check"); await settle(400);

/* ---- menús ---- */
await p.click(".rl-role.on .rl-more");
check((await p.locator(".rl-menu button").allInnerTexts()).join("|") === "Cambiar nombre|Duplicar|Eliminar", "menú del rol: Cambiar nombre / Duplicar / Eliminar");
await p.mouse.click(5, 5); await settle(200);
await p.click('.rl-table[data-table="Clientes"] .rl-more');
check((await p.locator(".rl-menu button").first().innerText()).startsWith("Copiar filtro de tabla desde"), "menú de tabla: «Copiar filtro de tabla desde…»");
await p.mouse.click(5, 5);

/* ---- cerrar con cambios: confirmación; no guardar ---- */
await p.click("#rl-close");
check((await p.locator(".rl-confirm").innerText()).includes("Los cambios no guardados se perderán"), "cerrar con cambios: «Guardar cambios»");
await p.click("#rl-c-no"); await settle(200);
check((await p.locator(".rl-dlg").count()) === 0, "No guardar cierra");
check(!((await model()).meta?.roles || []).length, "No guardar: ningún rol creado");

/* ---- guardar de verdad ---- */
await p.click('#ribbon [data-act="roles"]'); await p.waitForSelector(".rl-dlg");
await p.click("#rl-new-role"); await p.keyboard.type("Chile"); await p.keyboard.press("Enter");
await p.click('.rl-table[data-table="Clientes"]'); await p.click("#rl-r-new"); await p.selectOption(".rl-col-s", "Pais"); await p.fill(".rl-val", "Chile"); await p.locator(".rl-val").blur(); await settle(400);
await p.click("#rl-new-role"); await p.keyboard.type("UsuarioPais"); await p.keyboard.press("Enter");
await p.click('.rl-table[data-table="Clientes"]'); await p.click("#rl-switch");
await p.fill("#rl-dax", '[Pais] = IF(USERPRINCIPALNAME() = "chile@example.test", "Chile", "España")'); await p.click("#rl-dax-check"); await settle(500);
await p.click("#rl-save"); await settle(900);
const m1 = await model();
check(m1.meta.roles.length === 2 && m1.meta.roles[0].name === "Chile" && m1.meta.roles[0].filters.Clientes === '[Pais] == "Chile"', "Guardar: roles en meta.roles " + JSON.stringify(m1.meta.roles.map((r) => r.filters)));
check((await p.locator(".rl-dlg").count()) === 0, "Guardar cierra el diálogo");

/* ---- reabrir: la regla visual se reconstruye ---- */
await p.click('#ribbon [data-act="roles"]'); await p.waitForSelector(".rl-dlg");
check((await p.locator(".rl-role .rl-nm").allInnerTexts()).join("|") === "Chile|UsuarioPais", "reabrir: lista de roles");
await p.click('.rl-role[data-role="Chile"]'); await p.click('.rl-table[data-table="Clientes"]');
check((await p.locator(".rl-row").count()) === 1 && (await p.locator(".rl-val").inputValue()) === "Chile" && (await p.locator(".rl-col-s").inputValue()) === "Pais", "reabrir: se reconstruye la regla visual");
check((await p.locator('.rl-table[data-table="Clientes"] .rl-fil').count()) === 1, "icono de filtro en la tabla con regla");
await p.click('.rl-role[data-role="UsuarioPais"]'); await p.click('.rl-table[data-table="Clientes"]');
check((await p.locator("#rl-dax").count()) === 1, "un DAX a medida abre el editor DAX");
await p.click("#rl-close"); await settle(200);

/* ---- Ver como ---- */
await p.click('#ribbon [data-act="viewas"]'); await p.waitForSelector(".va-dlg");
t = await p.locator(".va-dlg").innerText();
check(/Ver como roles/.test(t) && /Ninguno/.test(t) && /Chile/.test(t) && /UsuarioPais/.test(t) && /Otro usuario/.test(t), "Ver como roles: Ninguno, roles, Otro usuario");
check(await p.locator("#va-none").isChecked() && await p.locator("#va-user").isHidden(), "«Ninguno» marcado y sin campo de usuario");
await p.check("#va-other");
check(!(await p.locator("#va-none").isChecked()) && await p.locator("#va-user").isVisible(), "«Otro usuario» desmarca Ninguno y muestra el cuadro de texto");
await p.uncheck("#va-other"); await p.check('[data-role="Chile"]');
bodies.length = 0;
await p.click("#va-ok"); await settle(1500);
check(await p.locator("#viewasbar").isVisible() && (await p.locator("#viewasbar").innerText()).includes("Chile") && (await p.locator("#viewasbar").innerText()).includes("Detener la visualización"), "barra amarilla con «Detener la visualización»");
check(bodies.length > 0 && bodies.every((x) => JSON.stringify(x.as) === '["Chile"]'), "la UI envía as:[Chile] a /api/query: " + bodies.length + " consultas");
const total1 = await cardText();
check(total1 !== total0, "el total cambia al ver como Chile (" + total0 + " -> " + total1 + ")");
await p.click("#viewas-stop"); await settle(1200);
check(!(await p.locator("#viewasbar").isVisible()) && (await cardText()) === total0, "Detener la visualización restablece el total");

/* ---- Otro usuario + USERPRINCIPALNAME ---- */
await p.click('#ribbon [data-act="viewas"]'); await p.waitForSelector(".va-dlg");
await p.check("#va-other"); await p.fill("#va-user", "chile@example.test"); await p.check('[data-role="UsuarioPais"]');
bodies.length = 0;
await p.click("#va-ok"); await settle(1500);
const tChile = await cardText();
check(bodies.some((x) => x.user === "chile@example.test" && x.as[0] === "UsuarioPais"), "la UI envía user y as");
check(tChile === total1, "USERPRINCIPALNAME simulado: el rol por usuario da el mismo total que el rol Chile (" + tChile + ")");
await p.click("#viewas-stop"); await settle(800);
await p.click('#ribbon [data-act="viewas"]'); await p.waitForSelector(".va-dlg");
await p.check("#va-other"); await p.fill("#va-user", "otro@example.test"); await p.check('[data-role="UsuarioPais"]'); await p.click("#va-ok"); await settle(1500);
check((await cardText()) !== tChile && (await cardText()) !== total0, "otro usuario: otro total (" + await cardText() + ")");
await p.click("#viewas-stop"); await settle(800);

/* ---- eliminar y renombrar ---- */
await p.click('#ribbon [data-act="roles"]'); await p.waitForSelector(".rl-dlg");
await p.click('.rl-role[data-role="UsuarioPais"] .rl-more'); await p.locator(".rl-menu button", { hasText: "Eliminar" }).click();
await p.click('.rl-role[data-role="Chile"] .rl-more'); await p.locator(".rl-menu button", { hasText: "Cambiar nombre" }).click();
await p.keyboard.press("Control+A"); await p.keyboard.type("Pais Chile"); await p.keyboard.press("Enter");
await p.click("#rl-save"); await settle(900);
const m2 = await model();
check(m2.meta.roles.length === 1 && m2.meta.roles[0].name === "Pais Chile" && m2.meta.roles[0].filters.Clientes === '[Pais] == "Chile"', "eliminar y renombrar se guardan: " + JSON.stringify(m2.meta.roles.map((r) => r.name)));
await p.request.delete(url + "/api/roles?name=" + encodeURIComponent("Pais Chile"));

/* ---- consola ---- */
check(errors.length === 0, "0 errores de consola" + (errors.length ? ": " + errors.join(" | ") : ""));
/* ---- G5: el DAX escrito sin pulsar ✓ se conserva al cambiar de tabla/rol y al Guardar ---- */
await p.evaluate(() => { document.querySelectorAll(".mdl-modal").forEach((x) => x.remove()); ACT.roles(); });
await p.click("#rl-new-role"); await p.keyboard.type("Sin confirmar"); await p.keyboard.press("Enter"); await settle(200);
await p.click('.rl-table[data-table="Clientes"]'); await p.click("#rl-switch"); await p.waitForSelector("#rl-dax");
await p.fill("#rl-dax", "FALSE()");
await p.locator(".rl-role").first().click(); await p.click('.rl-role[data-role="Sin confirmar"]');
check((await p.locator("#rl-dax").count()) === 1 && (await p.inputValue("#rl-dax")) === "FALSE()", "G5: cambiar de rol conserva el DAX sin confirmar");
await p.fill("#rl-dax", "1 = 0"); await p.click("#rl-save"); await settle(1200);
check(((await model()).meta.roles || []).some((r) => r.name === "Sin confirmar" && Object.values(r.filters || {}).includes("1 = 0")), "G5: Guardar sin pulsar ✓ guarda el filtro escrito");

console.log(`\n${pass} ok, ${fail} fallos`);
await b.close();
