import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const read = (name) => readFileSync(new URL(`../web/${name}`, import.meta.url), "utf8");
const context = vm.createContext({ window: {}, ACT: {}, CTXX() {}, TextEncoder, URL, tr: (s) => s });
const charts = read("charts.js");
vm.runInContext(charts.slice(charts.indexOf("function webUrl("), charts.indexOf("const crossMode")), context);
vm.runInContext(read("export.js").replace("window.OBX = {", "window.OBX = { pdfFile,"), context);
const { pdfFile, pptx } = context.window.OBX;

const box = { x: 1, y: 2, w: 10, h: 20 };
const url = "https://example.org/?a=1&b=2";
const links = [
  { ...box, url },
  { ...box, page: 1 },
  { ...box, url: "https://user:password@example.org" },
  { ...box, url: "file://example.org/report" },
  { ...box, page: 20 },
];
const pixels = new Uint8Array([0]);
const page = { w: 100, h: 100, pw: 100, ph: 100, jpg: pixels, png: pixels, text: [] };
const input = [{ ...page, links }, page];
const decode = (bytes) => new TextDecoder().decode(bytes);

const pdf = decode(pdfFile(input));
assert.equal(pdf.match(/\/Subtype\/Link/g)?.length, 2);
assert.ok(pdf.includes(`/URI<${Buffer.from(url).toString("hex")}>`));
assert.ok(pdf.includes("/Dest[6 0 R/Fit]"));

const ppt = decode(pptx(input));
assert.equal(ppt.match(/<a:hlinkClick /g)?.length, 2);
assert.ok(ppt.includes('Target="https://example.org/?a=1&amp;b=2" TargetMode="External"'));
assert.ok(ppt.includes('action="ppaction://hlinksldjump"'));
