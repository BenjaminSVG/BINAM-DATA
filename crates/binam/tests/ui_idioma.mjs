// Cada idioma completo: ejemplo en inglés y nombres nuevos.  node ui_idioma.mjs <url> <outdir>
import { createRequire } from "node:module";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);

const b = await chromium.launch({ channel: "msedge", headless: true });
let pass = 0, fail = 0;
const errors = [];
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
async function open(lang) {
  const ctx = await b.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript((l) => { localStorage.setItem("binam.lang", l); localStorage.setItem("binam.privacy.accepted", "1"); }, lang);
  const p = await ctx.newPage();
  p.on("pageerror", (e) => errors.push(String(e)));
  p.on("dialog", (d) => d.accept());
  await p.goto(url);
  await p.waitForFunction(() => typeof S !== "undefined" && S.model?.tables?.length && S.report?.pages?.length);
  return p;
}
const figures = (p, names) => p.evaluate(async (m) => (await window.api("POST", "/api/dax", { query: "EVALUATE ROW(" + m.map((n, i) => `"c${i}", [${n}]`).join(",") + ")" })).results[0].rows[0], names);
// todo lo que el usuario puede leer del informe: nombres, medidas y su DAX, páginas, títulos y valores de texto
const texts = (p) => p.evaluate(async () => {
  const out = [S.model.name, ...S.model.measures.flatMap((m) => [m.name, m.expression]), ...S.report.pages.flatMap((g) => [g.name, ...g.visuals.map((v) => v.format?.title?.text || "")])];
  for (const t of S.model.tables) {
    out.push(t.name, ...t.columns.map((c) => c.name));
    for (const c of t.columns) if (/text|string/.test(c.type || c.dtype || "text")) out.push(...(await window.api("POST", "/api/dax", { query: `EVALUATE VALUES('${t.name}'[${c.name}])` })).results[0].rows.map((r) => String(r[0])));
  }
  return out;
});
const SPANISH = /[áéíóúñ]|\b(ventas|productos?|clientes?|calendario|margen|costo|precio|pa[ií]s|ciudad|segmento|fecha|mes|trimestre|cantidad|descuento|unidades|pedidos|resumen|categor[ií]a|bicicletas|ropa|tabla|matriz|barras|columnas|l[ií]neas|tarjeta|de|por|y)\b/i;

try {
  const en = await open("en");
  const et = await texts(en);
  const left = [...new Set(et.filter((s) => SPANISH.test(s) && !["Córdoba", "Valparaíso"].includes(s)))];
  check(!left.length, "el ejemplo en inglés no deja nada en español" + (left.length ? " — " + left.slice(0, 12).join(" | ") : ""));
  check(["Sales", "Products", "Summary", "Mountain 1", "Customer 001", "January"].every((s) => et.includes(s)), "nombres, páginas y datos traducidos");
  const enFig = await figures(en, ["Sales", "Cost", "Margin %", "Units", "Orders", "Active customers", "Sales last year", "Growth %", "Margin vs average"]);
  for (let i = 0; i < 3; i++) {
    await en.evaluate((n) => { setView("report"); S.page = n; S.sel = S.cross = null; renderAll(); }, i);
    await en.waitForTimeout(1500);
    const bad = await en.evaluate(() => [...document.querySelectorAll(".visual")].map((v) => v.innerText).filter((t) => /error|does not exist|no existe/i.test(t)));
    check(!bad.length, "página " + (i + 1) + " del ejemplo en inglés sin errores" + (bad.length ? " — " + bad[0].slice(0, 120) : ""));
  }
  const es = await open("es");
  const st = await texts(es);
  check(["Ventas", "Productos", "Resumen", "Montaña 1", "Cliente 001", "enero"].every((s) => st.includes(s)), "el ejemplo en español, como siempre");
  // sin haber tocado nada, el ejemplo del arranque vuelve al idioma de quien entra
  await es.evaluate(async () => { S.model = await window.api("POST", "/api/import/sample", ""); });
  await es.reload(); await es.waitForFunction(() => S.model?.tables?.length && S.report?.pages);
  const st2 = await texts(es);
  check(["Ventas", "Productos", "Resumen", "Montaña 1", "Cliente 001", "enero"].every((s) => st2.includes(s)), "«Cargar ejemplo» en español abre el español");
  const esFig = await figures(es, ["Ventas", "Costo", "Margen %", "Unidades", "Pedidos", "Clientes activos", "Ventas año anterior", "Crecimiento %", "Margen vs promedio"]);
  check(JSON.stringify(esFig) === JSON.stringify(enFig), "las cifras coinciden en los dos idiomas (" + esFig.join(", ") + " / " + enFig.join(", ") + ")");

  const en2 = await open("en");
  await en2.evaluate(async () => { await window.api("POST", "/api/import/sample", ""); await loadAll(); });
  check((await en2.evaluate(() => S.model.tables.map((t) => t.name).join())).includes("Sales"), "«Use sample data» en inglés abre el inglés");
  await en2.evaluate(() => { setView("report"); addPage(); });
  check((await en2.evaluate(() => S.report.pages.at(-1).name)) === "Page 1", "página nueva: Page 1");
  const steps = await en2.evaluate(async () => {
    await ACT.transform?.();
    PQ.list.length = 0;
    await newQuery(tr("Consulta"), 'let\n    Origen = Csv.Document("a,b"),\n    #"Encabezados promovidos" = Table.PromoteHeaders(Origen),\n    T = Table.AddColumn(#"Encabezados promovidos", "Origen", each 1)\nin\n    T');
    return [PQ.list[0].name, PQ.list[0].m];
  });
  check(steps[0] === "Query" && /Source = Csv/.test(steps[1]) && /#"Promoted Headers" = Table\.PromoteHeaders\(Source\)/.test(steps[1]) && /"Origen", each 1/.test(steps[1]), "consulta y pasos nuevos en inglés, sin tocar las cadenas (" + steps.join(" / ") + ")");
  const server = await en2.evaluate(async () => {
    const real = await window.api("DELETE", "/api/calc/column?table=Sales&name=nada").catch((e) => e.message);
    return [real, ...["DQ040 Este visual usa más de un origen DirectQuery.", "[OBC440] Parte dañada: a.xml (crc)", "ya existe una tabla llamada «Ventas»",
      "DataSource.Error: Binam Data no admite Pdf.Tables. Exporta la tabla a CSV o Excel y carga ese archivo.", "La función «F» admite hasta 2 argumentos", "no se puede ordenar Sales[A] por Sales[B]: la relación entre ambas columnas no es uno a uno"].map(engineMessage)];
  });
  check(server.every((m) => typeof m === "string" && !/[áéíóúñ«]|\b(el|la|no se|una?)\b/i.test(m)), "mensajes del servidor en inglés (" + server.join(" | ") + ")");
  check(server[3] === "a table named “Ventas” already exists" && server[2] === "[OBC440] Damaged part: a.xml (crc)", "los huecos y los códigos se conservan");
} catch (e) { check(false, String(e.message).split("\n")[0]); }
check(!errors.length, "sin errores de página" + (errors.length ? " — " + errors[0] : ""));
console.log(`${pass} passed, ${fail} failed`);
await b.close();
