// Pruebas hostiles del sobre de datos vivos (web/vivo/cifrado.js) y de cómo lo abre el visor (web/vivo/viewer.js).
// Sin navegador ni red: `node cifrado_vivo.mjs`
import fs from "node:fs";

const web = (name) => fs.readFileSync(new URL("../web/vivo/" + name, import.meta.url), "utf8");
globalThis.window = globalThis;
window.tr = (s) => s;
new Function(web("cifrado.js"))();
const { sellar, abrir, revisar } = window.CIFRADO;

let pass = 0, fail = 0;
const check = (ok, msg) => { ok ? pass++ : fail++; if (!ok) { console.log("FAIL " + msg); process.exitCode = 1; } };
const logged = [];
for (const k of ["log", "info", "warn", "error", "debug"]) {
  const real = console[k].bind(console);
  console[k] = (...a) => { logged.push(a.join(" ")); real(...a); };
}
const rejects = async (box, msg, password = PASS) => {
  try { await abrir(box, password); check(false, "se abrió: " + msg); } catch (e) { check(!String(e.message).includes(PASS), msg); }
};

const PASS = "clave hostil: siete nubes verdes", SECRET = "SECRETO-DEL-INFORME";
const text = JSON.stringify({ v: 1, name: SECRET });
const box = await sellar(text, PASS), other = await sellar(text + " ", PASS);
check((await abrir(box, PASS)) === text, "ida y vuelta");
check(box.salt !== other.salt && box.iv !== other.iv, "sal e IV nuevos en cada llamada");
const again = await sellar(text, PASS);
check(again.salt !== box.salt && again.iv !== box.iv && again.ct !== box.ct, "el mismo texto se sella distinto cada vez");
check(!JSON.stringify(box).includes(SECRET) && !JSON.stringify(box).includes(PASS), "ni el contenido ni la contraseña en el sobre");

await rejects(box, "contraseña errónea", "otra contraseña distinta");
await rejects(box, "contraseña vacía", "");

/* un byte cambiado en cada parte */
const flip = (s, at) => { const b = Buffer.from(s, "base64"); b[at < 0 ? b.length + at : at] ^= 1; return b.toString("base64"); };
const ct = Buffer.from(box.ct, "base64");
for (const [name, changed] of [["sal", { salt: flip(box.salt, 0) }], ["IV", { iv: flip(box.iv, 11) }], ["texto cifrado", { ct: flip(box.ct, 0) }],
  ["mitad del texto cifrado", { ct: flip(box.ct, (ct.length - 16) >> 1) }], ["etiqueta", { ct: flip(box.ct, -1) }]]) await rejects({ ...box, ...changed }, "byte cambiado: " + name);

/* cada carácter de la cabecera serializada */
const raw = JSON.stringify(box), header = raw.indexOf('"ct":"');
let opened = [];
for (let i = 0; i < header; i++) {
  const altered = raw.slice(0, i) + String.fromCharCode(raw.charCodeAt(i) ^ 1) + raw.slice(i + 1);
  let parsed;
  try { parsed = JSON.parse(altered); } catch { continue; }
  try { await abrir(parsed, PASS); opened.push(i); } catch { /* rechazado */ }
}
check(!opened.length, "ningún byte de la cabecera puede cambiar (" + opened + ")");

/* truncado, vacío, con datos añadidos */
for (const [name, ctext] of [["vacío", ""], ["un byte", "AA=="], ["sin etiqueta", ct.subarray(0, -16).toString("base64")], ["cortado", ct.subarray(0, -1).toString("base64")],
  ["cortado en base64", box.ct.slice(0, -4)], ["byte añadido", Buffer.concat([ct, Buffer.from([0])]).toString("base64")], ["basura añadida", box.ct + "AAAA"],
  ["espacio añadido", box.ct + "\n"]]) await rejects({ ...box, ct: ctext }, "texto cifrado " + name);
for (const cut of [0, 1, raw.length >> 1, raw.length - 1]) {
  let parsed = null;
  try { parsed = JSON.parse(raw.slice(0, cut)); } catch { /* el visor no llega a tener sobre */ }
  check(parsed === null, "JSON truncado en " + cut);
}
/* base64 no canónico: el mismo contenido escrito de otra forma también es un archivo alterado */
const ABC = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
for (const size of [1, 2]) {
  let b = box;
  for (let pad = ""; !b.ct.endsWith("=".repeat(size)) || (size === 1 && b.ct.endsWith("==")); pad += " ") b = await sellar(text + pad, PASS);
  const at = b.ct.length - size - 1;
  await rejects({ ...b, ct: b.ct.slice(0, at) + ABC[ABC.indexOf(b.ct[at]) ^ 1] + b.ct.slice(at + 1) }, "bits sobrantes del base64 cambiados, relleno " + size);
  await rejects({ ...b, ct: b.ct.slice(0, -size) }, "relleno quitado " + size);
}

/* parámetros, versión y algoritmo: se rechazan antes de derivar */
const derive = crypto.subtle.deriveKey.bind(crypto.subtle);
let derivations = 0;
crypto.subtle.deriveKey = (...a) => { derivations++; return derive(...a); };
const bad = [["iter", 0], ["iter", 1], ["iter", 599999], ["iter", 5000001], ["iter", 1e12], ["iter", -600000], ["iter", 600000.5], ["iter", "600000"], ["iter", null],
  ["v", 0], ["v", 2], ["v", "1"], ["kdf", "PBKDF2-SHA1"], ["kdf", "scrypt"], ["cipher", "AES-128-GCM"], ["cipher", "AES-256-CBC"], ["binam", "cifrado2"],
  ["salt", ""], ["salt", "AAAA"], ["salt", 5], ["salt", "!".repeat(24)], ["iv", ""], ["iv", box.salt], ["ct", null], ["ct", ["AAAA"]], ["extra", 1]];
for (const [k, v] of bad) await rejects({ ...box, [k]: v }, `parámetro ${k}=${JSON.stringify(v)}`);
for (const k of Object.keys(box)) { const b = { ...box }; delete b[k]; await rejects(b, "falta " + k); }
for (const x of [null, undefined, "", 1, [], {}]) await rejects(x, "no es un sobre: " + JSON.stringify(x));
await rejects({ ...box, ct: "A".repeat((64 << 20) + 4) }, "texto cifrado mayor que el tope");
check(derivations === 0, "ningún parámetro hostil llega a derivar la clave (" + derivations + ")");
crypto.subtle.deriveKey = derive;
await rejects({ ...box, iter: 600001 }, "iteraciones cambiadas dentro de rango");

/* piezas intercambiadas entre dos archivos */
for (const k of ["salt", "iv", "ct"]) await rejects({ ...box, [k]: other[k] }, "pieza de otro archivo: " + k);
check(revisar(box) === undefined, "el sobre intacto sigue valiendo");

/* ---------- el visor: DOM mínimo; solo se mira qué enseña ---------- */
const element = () => ({ value: "", textContent: "", children: [], on: {}, setAttribute() {}, focus() {}, select() {}, remove() { this.removed = true; },
  append(...n) { this.children.push(...n); }, addEventListener(type, f) { this.on[type] = f; } });
const tick = () => new Promise((ok) => setTimeout(ok, 5));
async function until(f) { for (let i = 0; i < 2000 && !f(); i++) await tick(); return f(); }
async function view(body, { office } = {}) {
  const ids = [], shown = [], loaded = [];
  const doc = { documentElement: { hasAttribute: () => true, dataset: {} }, body: { append: (n) => loaded.push(n), replaceChildren: (n) => shown.push(n.textContent) },
    createElement: () => { const e = element(); ids.push(e); return e; }, getElementById: (id) => (id === "vivo-msg" && shown.length ? {} : null) };
  const win = { document: doc, crypto, CIFRADO: window.CIFRADO, addEventListener() {},
    fetch: async () => new Response(body), ...(office !== undefined && { Office: { onReady: (f) => f(), context: { document: { settings: { get: () => office } } } } }) };
  win.parent = win;
  new Function("window", "document", "navigator", "tr", web("viewer.js"))(win, doc, { language: "es" }, window.tr);
  const by = (id) => ids.find((e) => e.id === id);
  await until(() => shown.length || by("vivo-password"));
  return { shown, loaded, by };
}
async function attempt(v, password) {
  v.by("vivo-password").value = password;
  v.by("vivo-error").textContent = "";
  v.by("vivo-abrir").on.click();
  await until(() => v.shown.length || /incorrecta/.test(v.by("vivo-error").textContent));
}
const nothingLoaded = (v) => v.loaded.every((n) => n.id === "vivo-clave");
const locked = await view(raw);
await attempt(locked, "otra contraseña distinta");
check(/incorrecta/.test(locked.by("vivo-error").textContent) && !locked.shown.length && nothingLoaded(locked), "visor: contraseña errónea, error claro y nada cargado");
check(!locked.by("vivo-abrir").disabled, "visor: se puede reintentar");
await attempt(locked, PASS);
check(/ningún informe/.test(locked.shown[0]) && locked.by("vivo-clave").removed, "visor: con la buena descifra (este contenido no es un informe)");
const altered = await view(JSON.stringify({ ...box, ct: flip(box.ct, -1) }));
await attempt(altered, PASS);
check(/alterado/.test(altered.by("vivo-error").textContent) && !altered.shown.length && nothingLoaded(altered), "visor: etiqueta alterada, nada cargado");
for (const [name, body, message, options] of [
  ["parámetros hostiles", JSON.stringify({ ...box, iter: 1e12 }), /no es válido/],
  ["versión desconocida", JSON.stringify({ ...box, v: 9 }), /no es válido/],
  ["marca cambiada", JSON.stringify({ ...box, binam: "cifradp" }), /ningún informe/],
  ["vacío", "", /No se pudo mostrar/],
  ["truncado", raw.slice(0, raw.length >> 1), /No se pudo mostrar/],
  ["datos añadidos", raw + "{}", /No se pudo mostrar/],
  ["complemento: truncado", "", /No se pudo mostrar/, { office: raw.slice(0, 40) }],
  ["complemento: parámetros hostiles", "", /no es válido/, { office: JSON.stringify({ ...box, iter: 0 }) }],
  ["complemento: marca cambiada", "", /ningún informe/, { office: JSON.stringify({ ...box, binam: "x" }) }],
]) {
  const v = await view(body, options);
  check(message.test(v.shown[0] || "") && nothingLoaded(v), `visor, ${name}: ${v.shown[0]}`);
}
check(!logged.some((l) => l.includes(PASS)), "la contraseña no sale por la consola");

console.log(`${pass} passed, ${fail} failed`);
