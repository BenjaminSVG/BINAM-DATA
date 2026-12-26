import { createRequire } from "node:module";
import assert from "node:assert/strict";

const require = createRequire(process.env.PW_FROM || import.meta.url);
const { chromium } = require("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await ctx.addInitScript(() => localStorage.setItem("binam.privacy.accepted", "1"));
  const p = await ctx.newPage();
  await p.goto(process.argv[2] || "http://localhost:8795");
  await p.waitForFunction(() => S.report && window.PGF);
  await p.evaluate(() => { addPage(); PGF && ACT.pgsize(); });
  const type = p.locator('[data-fmt="page.size.type"]');
  assert.equal(await type.inputValue(), "16:9");
  assert.equal(await p.locator('[data-fmt="page.size.size"]').inputValue(), "1920x1080");
  await type.selectOption("4:3");
  assert.equal(await p.locator('[data-fmt="page.size.size"]').inputValue(), "960x720");
  await type.selectOption("letter");
  assert.equal(await p.locator('[data-fmt="page.size.size"]').inputValue(), "816x1056");
  await type.selectOption("custom");
  assert.equal(await p.locator('[data-fmt="page.size.w"]').inputValue(), "816");
  await type.selectOption("tooltip");
  const size = p.locator('[data-fmt="page.size.size"]');
  assert.equal(await size.inputValue(), "400x300");
  await size.selectOption("320x240");
  await p.locator('[data-fmt="page.size.va"]').selectOption("top");
  const current = await p.evaluate(() => ({
    size: PGF.size(page()), tooltip: page().tooltip, display: page().pbi.displayOption,
    zoom: S.zEff, top: $("#pagebox").style.marginTop,
  }));
  assert.deepEqual(current, { size: { type: "tooltip", w: 320, h: 240, va: "top" }, tooltip: true, display: "ActualSize", zoom: 1, top: "0px" });
  console.log("PASS tamaños 16:9, 4:3, Carta, Personalizado y Tooltip 320x240; tamaño real y alineación Superior");

  const image = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");
  for (const [key, action] of [["bg", "pgbg"], ["wp", "pgwp"]]) {
    await p.evaluate((act) => ACT[act](), action);
    const input = p.locator(`[data-fmt="page.${key}.fit"]`);
    assert.equal(await input.isDisabled(), true);
    const [chooser] = await Promise.all([p.waitForEvent("filechooser"), p.locator(`[data-fmt="page.${key}.img"]`).click()]);
    await chooser.setFiles({ name: "fondo.png", mimeType: "image/png", buffer: image });
    for (const fit of ["fit", "stretch", "fill"]) {
      await input.selectOption(fit);
      assert.equal(await p.evaluate((k) => page()[k].fit, key), fit);
      if (fit !== "fill") {
        const rendered = await p.evaluate((k) => $(k === "bg" ? "#canvas > .pgbg" : "#canvaswrap").style.backgroundSize, key);
        assert.equal(rendered, "100% 100%");
      }
    }
    const transparency = p.locator(`[data-fmt="page.${key}.transp"]`);
    await transparency.fill("47");
    await transparency.dispatchEvent("change");
    assert.equal(await p.evaluate((k) => page()[k].transp, key), 47);
  }
  console.log("PASS fondo y papel tapiz con imagen, ajuste y transparencia");
} finally {
  await browser.close();
}
