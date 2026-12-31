// Banco de medición de lo que se nota al usar el programa: abrir, pintar una página, filtrar y cambiar de página.
// No es una prueba (la verificación no lo ejecuta). Con datos inventados, contra un servidor propio en una carpeta temporal:
//   PW_FROM=<package.json con playwright-core> node bench_ui.mjs <binam.exe> [repeticiones]
// BENCH_ROWS cambia las filas (100 000 de serie).
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const exe = process.argv[2], times = Number(process.argv[3] || 10), rows = Number(process.env.BENCH_ROWS || 100_000), port = 8798;
if (!exe) throw new Error("uso: node bench_ui.mjs <binam.exe> [repeticiones]");
const url = `http://127.0.0.1:${port}`, token = randomBytes(32).toString("hex"), dir = fs.mkdtempSync(path.join(os.tmpdir(), "binam_bench_"));
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.toUpperCase().startsWith("BINAM")));
const server = spawn(exe, ["--port", String(port), "--empty"], { env: { ...env, APPDATA: dir, BINAM_DATA_DIR: path.join(dir, "datos"), BINAM_SESSION_TOKEN: token }, cwd: dir, stdio: "ignore" });
const api = async (method, route, body) => {
  const r = await fetch(url + route, { method, headers: { "X-Binam-Token": token }, body: body === undefined ? undefined : typeof body === "string" ? body : JSON.stringify(body) });
  if (!r.ok) throw new Error(`${route}: ${await r.text()}`);
};
const median = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
let browser;
try {
  for (let i = 0; i < 100; i++) { try { await api("GET", "/api/model"); break; } catch { await new Promise((r) => setTimeout(r, 100)); } }
  let fact = "id;prod;fecha;qty;precio\n";
  for (let i = 0; i < rows; i++) fact += `${i};p${i % 200};2024-${String(i % 12 + 1).padStart(2, "0")}-${String(i % 28 + 1).padStart(2, "0")};${i % 9 + 1};${i % 50}.5\n`;
  let dim = "prod;cat\n";
  for (let p = 0; p < 200; p++) dim += `p${p};c${p % 7}\n`;
  await api("POST", "/api/import/csv?name=F", fact);
  await api("POST", "/api/import/csv?name=D", dim);
  await api("POST", "/api/relationships", { from: ["F", "prod"], to: ["D", "prod"] });
  await api("POST", "/api/measures", { name: "Ing", home: "F", expression: "SUMX(F, F[qty] * F[precio])" });

  browser = await chromium.launch({ channel: "msedge", headless: true });
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 }, extraHTTPHeaders: { "X-Binam-Token": token }, bypassCSP: true });
  await ctx.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const p = await ctx.newPage();
  let pending = 0, requests = 0, bytes = 0, last = 0;
  p.on("request", (r) => { if (r.url().includes("/api/")) { pending++; requests++; } });
  const end = (r) => { if (r.url().includes("/api/")) { pending--; last = performance.now(); } };
  p.on("requestfinished", end);
  p.on("requestfailed", end);
  p.on("response", (r) => { if (r.url().includes("/api/")) bytes += Number(r.headers()["content-length"] || 0); });
  const frame = () => p.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // ms desde la acción hasta la última respuesta y su pintado, con las peticiones que costó
  const measure = async (action) => {
    requests = bytes = 0;
    const t = performance.now();
    last = t;
    await action();
    while (pending > 0 || performance.now() - Math.max(last, t) < 150) await new Promise((r) => setTimeout(r, 5));
    await frame();
    return { ms: Math.max(last, t) - t, requests, kB: bytes / 1024 };
  };

  const results = {};
  const record = (name, m) => (results[name] ??= []).push(m);
  for (let i = 0; i < times; i++) record("abrir", await measure(async () => { await p.goto(url); await p.waitForFunction(() => typeof S !== "undefined" && S.report && S.model); }));
  await p.evaluate(() => {
    const g = (table, column) => ({ table, column }), ing = { type: "measure", name: "Ing" };
    const v = (id, type, x, y, groups, values) => ({ id, type, x, y, w: 6, h: 6, fields: { groups, values }, format: { title: {} }, filters: [], interactions: {} });
    const pages = S.report.pages;
    pages[0].visuals = [v("s", "slicer", 0, 0, [g("D", "cat")], []), v("c", "card", 6, 0, [], [ing]), v("b", "bar", 12, 0, [g("D", "cat")], [ing]), v("col", "column", 18, 0, [g("F", "prod")], [ing]),
      v("l", "line", 0, 6, [g("F", "fecha")], [ing]), v("t", "table", 6, 6, [g("F", "prod")], [ing]), v("d", "donut", 12, 6, [g("D", "cat")], [ing]), v("t2", "table", 18, 6, [g("D", "cat"), g("F", "fecha")], [ing])];
    pages.splice(1, pages.length - 1, { id: "p2", name: "Dos", visuals: [v("c2", "card", 0, 0, [], [ing])] });
    S.page = 0;
  });
  await measure(() => p.evaluate(() => renderAll()));
  if (process.env.BENCH_SHOT) await p.screenshot({ path: process.env.BENCH_SHOT });
  // BENCH_DETAIL: cuánto tarda en el motor cada consulta de la página, una a una
  if (process.env.BENCH_DETAIL) {
    const bodies = [];
    const keep = (r) => { if (r.url().endsWith("/api/query")) bodies.push(r.postData()); };
    p.on("request", keep);
    await measure(() => p.evaluate(() => renderCanvas()));
    p.off("request", keep);
    for (const body of bodies) {
      const ms = [];
      for (let i = 0; i < times; i++) { const t = performance.now(); await api("POST", "/api/query", body); ms.push(performance.now() - t); }
      console.log(Math.round(median(ms)), "ms", body);
    }
  }
  for (let i = 0; i < times; i++) record("pintar 8 visuales", await measure(() => p.evaluate(() => renderCanvas())));
  for (let i = 0; i < times; i++) record("filtrar con segmentador", await measure(() => p.evaluate((c) => { page().visuals[0].selected = [c]; renderCanvas(); }, "c" + (i % 7))));
  for (let i = 0; i < times; i++) record("tres filtros seguidos", await measure(() => p.evaluate(async (n) => { for (let k = 0; k < 3; k++) { page().visuals[0].selected = ["c" + ((n + k) % 7)]; renderCanvas(); await new Promise((r) => setTimeout(r, 30)); } }, i)));
  const tab = (n) => p.locator("#pagebar .pg[data-i], #pagebar .pg").nth(n);
  for (let i = 0; i < times; i++) {
    record("ir a la página 2", await measure(() => tab(1).click()));
    record("volver a la página 1", await measure(() => tab(0).click()));
  }
  // salir de una página que todavía se está pintando (sin filtro, que es lo que más cuesta)
  await measure(() => p.evaluate(() => { page().visuals[0].selected = []; renderCanvas(); }));
  for (let i = 0; i < times; i++) {
    record("salir de la página mientras pinta", await measure(() => p.evaluate(async () => { renderCanvas(); await new Promise((r) => setTimeout(r, 30)); S.page = 1; renderCanvas(); })));
    await measure(() => p.evaluate(() => { S.page = 0; renderCanvas(); }));
  }
  const table = Object.fromEntries(Object.entries(results).map(([k, v]) => [k, { ms: Math.round(median(v.map((m) => m.ms))), peticiones: median(v.map((m) => m.requests)), kB: Math.round(median(v.map((m) => m.kB))) }]));
  console.log(JSON.stringify(table, null, 1));
} finally {
  await browser?.close();
  server.kill();
}
