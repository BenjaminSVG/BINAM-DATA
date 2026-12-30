// Nota 105, «Comprobación en la app instalada» (fallos 9, 10 y 11), por el mismo camino que la interfaz: clics y teclado.
import { createRequire } from "node:module";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const url = process.argv[2] || "http://127.0.0.1:8795";
let passed = 0, failed = 0;
const check = (ok, name, got) => { ok ? passed++ : failed++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${ok ? "" : " → " + JSON.stringify(got)}`); };
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const p = await browser.newPage({ viewport: { width: 1654, height: 1000 } });
  await p.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  await p.click('#menutabs [data-tab="Archivo"]');
  await p.click('[data-act="sample"]');
  await p.waitForSelector(".visual .card-val", { timeout: 20000 });

  // una medida escrita en la barra de fórmulas
  const medida = async (formula) => {
    await p.click('#menutabs [data-tab="Inicio"]');
    await p.click('#ribbon [data-act="newmeasure"]');
    await p.fill("#fb-expr", formula);
    await p.click("#fb-ok");
  };
  await medida("Grande = 177809");
  await p.waitForFunction(() => S.model.measures.some((m) => m.name === "Grande"));
  await p.locator("#formulabar").waitFor({ state: "hidden" });
  check(await p.locator("#formulabar").isHidden(), "una medida válida se guarda y cierra la barra", await p.locator("#fb-msg").textContent().catch(() => ""));

  // 9: tarjeta nueva con la galería y el campo marcado en el panel Datos
  await p.locator("#pagebar").getByRole("button", { name: /Nueva página|\+/ }).first().click();
  await p.click('#vizpane .vi[data-type="card"]');
  const marcar = p.locator('#fieldtree input[aria-label="Grande"]');
  if (!(await marcar.isVisible())) await p.locator("#fieldtree").getByText("Ventas", { exact: true }).click();
  await marcar.check();
  const valor = p.locator("#canvas .visual .card-val");
  await valor.waitFor();
  const tipo = await p.evaluate(() => page().visuals[0].pbi?.visualType);
  check(tipo === "cardVisual", "la tarjeta creada con clics es cardVisual", tipo);
  check((await valor.textContent()) === "178 mil", "9: la tarjeta usa unidades automáticas", await valor.textContent());

  // 10: consulta DAX con una columna que no existe
  await p.click('#leftnav [data-view="dax"]');
  await p.click("#dax-editor");
  await p.keyboard.press("Control+a");
  await p.keyboard.insertText('EVALUATE ROW("x", SUM(Ventas[NoExiste]))');
  await p.click("#dax-run");
  await p.waitForFunction(() => /NoExiste/.test(document.querySelector("#view-dax").innerText.replace(document.querySelector("#dax-editor").value, "")));
  const error = await p.evaluate(() => document.querySelector("#view-dax").innerText);
  check(error.includes("Columna desconocida: Ventas[NoExiste]") && !/column Ventas/.test(error), "10: el error de la consulta está en español", error.slice(-300));

  // 11: medida con una columna que no existe
  await p.click('#leftnav [data-view="report"]');
  await medida("Mala = SUM(Ventas[NoExiste])");
  await p.waitForFunction(() => S.model.measures.some((m) => m.name === "Mala"));
  await p.waitForTimeout(800);
  const aviso = await p.evaluate(() => ({ visible: !document.querySelector("#formulabar")?.hidden, texto: document.querySelector("#fb-msg")?.textContent || "" }));
  check(aviso.visible && aviso.texto.includes("Columna desconocida: Ventas[NoExiste]"), "11: la medida rota se guarda con aviso de error", aviso);
  await p.fill("#fb-expr", "SUM(Ventas[Cantidad]) + 0");
  await p.click("#fb-ok");
  await p.waitForTimeout(800);
  check(await p.locator("#formulabar").isHidden() && (await p.evaluate(() => S.model.measures.filter((m) => m.name === "Mala").length)) === 1, "corregida, la medida queda sin aviso y sin duplicarse", await p.locator("#fb-msg").textContent().catch(() => ""));

  // R120: en una tabla importada, una medida decimal de Desktop conserva miles y decimales aunque el valor sea entero
  await p.locator("#fb-cancel").click({ timeout: 2000 }).catch(() => {});
  const celdas = await p.evaluate(async () => {
    const meta = S.model.meta;
    S.model = await api("PUT", "/api/meta", { ...meta, measures: { ...meta.measures, Grande: { nativeDataType: 8 } } });
    const campo = { type: "measure", name: "Grande" };
    const base = { type: "table", x: 0, y: 0, w: 400, h: 200, format: {}, filters: [], fields: { groups: [], values: [campo] } };
    S.report.pages[S.page].visuals = [{ ...base, id: "nativa", pbi: { visualType: "tableEx" } }, { ...base, id: "local", x: 420 }];
    renderCanvas();
    await new Promise((r) => setTimeout(r, 1000));
    return ["nativa", "local"].map((id) => document.querySelector(`.visual[data-id="${id}"] tbody td`)?.textContent);
  });
  check(celdas.join("|") === "177.809,00|177809", "R120/R139: la medida decimal importada lleva decimales y la propia sigue sin separar miles", celdas);
} finally {
  await browser.close();
}
console.log(`ui_ronda105 : ${passed} pasados, ${failed} fallados`);
process.exit(failed ? 1 : 0);
