// Lo que crea binam-data-mcp se abre y se dibuja en la ventana; los pozos de Rust son los de charts.js.
// node ui_mcp.mjs <url> <outdir>   (needs playwright-core and Microsoft Edge; binam-data-mcp compilado en release)
import { createRequire } from "node:module";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const [url = "http://localhost:8787"] = process.argv.slice(2);
const exe = process.env.BINAM_MCP || join(process.env.CARGO_TARGET_DIR || "target", "release", "binam-data-mcp.exe");
let pass = 0, fail = 0;
const check = (ok, msg) => { console.log((ok ? "PASS " : "FAIL ") + msg); ok ? pass++ : fail++; if (!ok) process.exitCode = 1; };
if (!existsSync(exe)) { console.log("FAIL no existe " + exe); process.exit(1); }

const dir = mkdtempSync(join(tmpdir(), "binam-data-mcp-ui-"));
writeFileSync(join(dir, "ventas.csv"), "Region,Importe\nNorte,100\nSur,50\n");
const TYPES = ["card", "multicard", "kpi", "gauge", "table", "matrix", "bar", "column", "stackbar", "stackcol", "line", "area", "combo", "pie", "donut", "treemap", "scatter", "slicer"];
const value = { values: "[Total]" };
const fields = (t) => (t === "card" || t === "gauge" ? value : t === "slicer" ? { groups: "ventas[Region]" } : t === "scatter" ? { groups: "ventas[Region]", x: "ventas[Importe]", y: "[Total]" } : { groups: "ventas[Region]", values: "[Total]" });
const visuals = TYPES.map((type) => ({ type, title: type, fields: fields(type) }));
const calls = [["open_file", { path: join(dir, "ventas.csv") }], ["create_measure", { table: "ventas", name: "Total", dax: "SUM(ventas[Importe])" }],
  ["create_page", { name: "Uno", visuals: visuals.slice(0, 9) }], ["create_page", { name: "Dos", visuals: visuals.slice(9) }], ["save", { path: join(dir, "r.binam") }]];
const meta = { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {} };
const input = calls.map(([name, args], i) => JSON.stringify({ jsonrpc: "2.0", id: i + 1, method: "tools/call", params: { name, arguments: args, _meta: meta } })).join("\n") + "\n";
const run = spawnSync(exe, ["--carpeta", dir], { input, encoding: "utf8" });
const replies = run.stdout.trim().split("\n").map((l) => JSON.parse(l));
check(replies.length === calls.length && replies.every((r) => r.result && !r.result.isError), "binam-data-mcp crea el informe");
const project = JSON.parse(readFileSync(join(dir, "r.binam"), "utf8"));
const wells = JSON.parse(spawnSync(exe, ["--pozos"], { encoding: "utf8" }).stdout);
rmSync(dir, { recursive: true, force: true });

const b = await chromium.launch({ channel: "msedge", headless: true });
// primero se carga el proyecto en una pagina aparte: el informe de ejemplo sigue consultando mientras se cambia
const setup = await b.newPage();
await setup.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
await setup.goto(url);
await setup.waitForSelector("#menutabs .mt");
const web = await setup.evaluate((types) => Object.fromEntries(types.map((t) => [t, TD[t].wells.map((w) => [w[0], w[3], w[2]])])), TYPES);
for (const t of TYPES) check(JSON.stringify(wells[t]) === JSON.stringify(web[t]), `pozos de ${t} iguales a charts.js: ${JSON.stringify(web[t])}`);
await setup.waitForTimeout(1500);
const status = await setup.evaluate(async (j) => (await fetch("/api/project", { method: "POST", body: JSON.stringify(j) })).status, project);
check(status === 200, "la ventana abre el proyecto");
await setup.close();

const p = await b.newPage({ viewport: { width: 1500, height: 900 } });
const errors = [];
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
p.on("pageerror", (e) => errors.push(String(e)));
p.on("response", (r) => r.status() >= 400 && errors.push(`${r.status()} ${r.url()} ${r.request().postData()}`));
await p.addInitScript(() => { try { localStorage.setItem("binam.privacy.accepted", "1"); } catch {} });
await p.goto(url);
await p.waitForSelector("#canvas .visual");
for (const i of [0, 1]) {
  await p.evaluate((n) => { S.page = n; renderAll(); }, i);
  await p.waitForTimeout(800);
  check((await p.locator("#canvas .visual").count()) === 9, `página ${i + 1}: 9 visuales dibujados`);
}

// Fase 2: con la ventana abierta, los cambios de la IA se aplican y Ctrl+Z los deshace.
const profile = process.env.BINAM_TEST_APPDATA;
if (!profile) check(false, "falta BINAM_TEST_APPDATA (lo pone verify_native.ps1)");
else {
  const sw = async () => {
    await p.click('.tbi[data-act="options"]');
    await p.click("#ai-cat");
    await p.click("#mcp-enabled");
    await p.waitForTimeout(800);
    await p.click("#op-ok");
  };
  check(await p.locator("#mcp-badge").isHidden(), "MCP empieza apagado");
  await sw();
  check(await p.locator("#mcp-badge").isVisible(), "al activarlo aparece el indicador");
  const ai = (calls) => new Promise((done) => {
    const child = spawn(exe, [], { env: { ...process.env, APPDATA: profile } });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.on("close", () => done(out.trim().split("\n").map((l) => JSON.parse(l))));
    child.stdin.end(calls.map(([name, args], i) => JSON.stringify({ jsonrpc: "2.0", id: i + 1, method: "tools/call", params: { name, arguments: args, _meta: meta } })).join("\n") + "\n");
  });
  const has = () => p.evaluate(() => S.model.measures.some((m) => m.name === "DeIA"));
  const pages = () => p.evaluate(() => S.report.pages.length);
  const before = await pages();
  const done = await ai([["connect_window", {}], ["create_measure", { table: "ventas", name: "DeIA", dax: "SUM(ventas[Importe])" }], ["create_page", { name: "De la IA", visuals: [{ type: "card", title: "con medida", fields: { values: "[DeIA]" } }] }]]);
  check(done.length === 3 && done.every((r) => r.result && !r.result.isError), "la IA conecta, crea una medida y una página: " + JSON.stringify(done.slice(1).map((r) => r.result?.content?.[0]?.text)));
  check((await has()) && (await pages()) === before + 1, "la ventana muestra la medida y la página");
  await p.locator("#canvas").click({ position: { x: 5, y: 5 } });
  await p.keyboard.press("Control+z");
  await p.waitForTimeout(1200);
  check((await pages()) === before && (await has()), "Ctrl+Z deshace la página");
  await p.keyboard.press("Control+z");
  await p.waitForTimeout(1200);
  check(!(await has()), "un segundo Ctrl+Z deshace la medida");
  await sw();
  check(await p.locator("#mcp-badge").isHidden(), "al apagarlo desaparece el indicador");
}
check(errors.length === 0, "sin errores de consola: " + errors.join(" | "));
await b.close();
console.log(`${pass} passed, ${fail} failed`);
