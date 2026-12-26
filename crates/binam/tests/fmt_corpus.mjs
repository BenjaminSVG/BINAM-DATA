// Replays corpus/eval/format_cases.json (answers of the real engine) through web/fmtval.js. Ratchet: MAX_BAD only goes down.
// usage: node crates/binam/tests/fmt_corpus.mjs
import fs from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const F = require("../web/fmtval.js");
const MAX_BAD = 1;
const here = new URL(".", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const cases = JSON.parse(fs.readFileSync(here + "../../../corpus/eval/format_cases.json", "utf8")).cases;
const OLE = -2209161600;
const date = (y, m, d) => Date.UTC(y, m - 1, d) / 1000;
// value expression -> JS value (only the shapes the corpus uses)
function val(e) {
  e = e.trim();
  if (e === "TRUE()") return true;
  if (e === "FALSE()") return false;
  if (e === "BLANK()") return null;
  let m;
  if ((m = /^"(.*)"$/.exec(e))) return m[1];
  const terms = e.split("+").map((x) => x.trim());
  if (terms.every((t) => /^(DATE\(\d+,\d+,\d+\)|TIME\(\d+,\d+,\d+\))$/.test(t))) {
    let s = 0, hasDate = false;
    for (const t of terms) {
      const a = t.match(/\d+/g).map(Number);
      if (t.startsWith("DATE")) { s += date(...a); hasDate = true; } else s += a[0] * 3600 + a[1] * 60 + a[2];
    }
    return { ole: ((hasDate ? s : OLE + s) - OLE) / 86400 };
  }
  if ((m = /^INT\((\d+)\)$/.exec(e))) return +m[1];
  if ((m = /^CURRENCY\(([\d.]+)\)$/.exec(e))) return +m[1];
  if (/^[-+\d.eE*/ ]+$/.test(e)) return Function(`return (${e})`)();
  throw new Error("skip");
}
const split = (s) => { const out = []; let cur = "", q = false, dep = 0; for (const ch of s) { if (ch === '"') q = !q; if (!q && ch === "(") dep++; if (!q && ch === ")") dep--; if (!q && !dep && ch === ",") { out.push(cur); cur = ""; } else cur += ch; } out.push(cur); return out; };
let bad = [], skipped = 0, n = 0;
for (const c of cases) {
  const m = /^FORMAT\((.*)\)$/s.exec(c.expr);
  let got;
  try {
    const args = split(m[1]);
    if (args.length < 2) throw new Error("skip");
    const unq = (s) => s.trim().slice(1, -1).replace(/""/g, '"');
    got = F.format(val(args[0]), unq(args[1]), args[2] ? unq(args[2]) : undefined);
  } catch (e) { if (e.message === "skip") { skipped++; continue; } got = { error: true }; }
  n++;
  const ok = c.error ? got && got.error : got === c.value;
  if (!ok) bad.push(`${c.expr}: got ${JSON.stringify(got)}, engine ${c.error ? "ERROR" : JSON.stringify(c.value)}`);
}
console.log(`fmtval: ${bad.length} / ${n} differ (${skipped} skipped)`);
bad.slice(0, 60).forEach((b) => console.log("   " + b));
if (bad.length > MAX_BAD) { console.log(`FAIL ${bad.length} > ${MAX_BAD}`); process.exit(1); }
console.log("PASS");
