// Usage: node ui_r120.mjs <server URL> <copy of enie.pbix> <new output.pbix> [copy of miembro.pbix]
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

const [url, source, output, member] = process.argv.slice(2);
assert(url && source && output && !fs.existsSync(output));
const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const b = await chromium.launch({ channel: "msedge", headless: true });
try {
  const p = await b.newPage({ viewport: { width: 1600, height: 1000 } });
  await p.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  if (process.env.DEV_WEB) {
    await p.route(/\/[a-z0-9_]+\.(js|css)$/, (r) => {
      const file = path.join(process.env.DEV_WEB, new URL(r.request().url()).pathname.slice(1));
      return fs.existsSync(file) ? r.fulfill({ path: file }) : r.continue();
    });
  }
  await p.goto(url);
  await p.waitForSelector("#menutabs .mt");
  assert.equal(await p.evaluate(() => NUM_LOC), "en-US");
  const open = (file) => p.evaluate(async (file) => {
    const send = (body) => api("POST", "/api/import_pbip", body);
    let result = await send({ path: file });
    if (result.status === "pending_confirmation") {
      result = await send({ path: file, confirm_paths: result.external_paths });
    }
    if (!result.ok) throw new Error(JSON.stringify(result));
    S.report = await api("GET", "/api/report");
    S.model = await api("GET", "/api/model");
    S.page = 0;
    renderCanvas();
    return page().visuals.find((v) => v.type === "column")?.id;
  }, file);
  const snapshot = async (id) => {
    const chart = p.locator(`.visual[data-id="${id}"]`);
    await chart.locator("svg text").first().waitFor({ state: "attached" });
    const table = p.locator("#canvas .visual table");
    await table.locator("tbody td").first().waitFor({ state: "attached" });
    const share = await table.evaluate((el) => {
      const header = [...el.querySelectorAll("thead th")].find((th) => th.textContent.includes("% Electrónica"));
      return header && [...el.querySelectorAll("tbody tr, tfoot tr")].map((tr) =>
        tr.cells[header.cellIndex - (tr.cells[0]?.colSpan ?? 1) + 1]?.textContent);
    });
    return {
      color: await chart.locator("svg rect[fill]").evaluateAll((nodes) => nodes.map((n) => n.getAttribute("fill").toUpperCase())),
      bg: await p.locator("#canvas").evaluate((el) => el.style.backgroundColor),
      wallpaper: await p.locator("#canvaswrap").evaluate((el) => el.style.backgroundColor),
      title: await chart.locator(".vh").textContent(),
      subtitle: await chart.locator(".pbi-subtitle").allTextContents(),
      labels: await chart.locator("svg text").allTextContents(),
      share,
    };
  };
  const before = await snapshot(await open(source));
  await p.evaluate((file) => api("POST", "/api/export_pbix", { path: file }), output);
  const after = await snapshot(await open(output));
  for (const [step, state] of [["original", before], ["reopened", after]]) {
    const checks = {
      palette: state.color.includes("#118DFF"),
      background: state.bg.includes("rgb(250, 250, 250)") && state.wallpaper === "rgb(230, 230, 230)",
      title: state.title === "Total Ventas" && state.subtitle.includes("por Categoría"),
      labels: state.labels.includes("1.2 mil"),
      share: state.share?.includes("0.93") && !state.share.includes("93.4 %"),
    };
    console.log(step, checks);
    if (Object.values(checks).some((ok) => !ok)) {
      console.error(state);
      process.exitCode = 1;
    }
  }
  if (member) {
    await open(member);
    const cards = p.locator("#canvas .card-val");
    const table = p.locator("#canvas .visual table");
    const years = p.locator("#canvas .visual").filter({ has: p.locator(".vh", { hasText: "Año" }) }).locator(".sl-t");
    await cards.nth(2).waitFor({ state: "attached" });
    await table.locator("tbody td").first().waitFor({ state: "attached" });
    await years.first().waitFor({ state: "attached" });
    const state = { cards: await cards.allTextContents(), years: await years.allTextContents(), units: await table.locator("tbody td:last-child").allTextContents() };
    console.log("miembro", state);
    assert.equal(state.cards[0], "2.73 mill.");
    assert.equal(state.cards[1], "0.36");
    assert(state.years.includes("2,023.00"));
    assert(state.units.includes("2,357.00"));
  }
} finally {
  await b.close();
}
