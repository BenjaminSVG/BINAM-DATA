// Fails when two scripts loaded by index.html declare the same top-level name (they share one global scope).
// usage: node js_dups.mjs [webdir]
import fs from "node:fs";
import path from "node:path";
const dir = process.argv[2] || path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "web");
const html = fs.readFileSync(path.join(dir, "index.html"), "utf8");
const files = [...html.matchAll(/<script[^>]+src="\/?([^"?]+\.js)/g)].map((m) => m[1]);
const seen = new Map(), dup = [];
for (const f of files) {
  const fp = path.join(dir, f);
  if (!fs.existsSync(fp)) continue;
  const names = new Set();
  for (const line of fs.readFileSync(fp, "utf8").split(/\r?\n/)) {
    let m = line.match(/^(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)/) || line.match(/^(?:const|let|var|class)\s+([A-Za-z_$][\w$]*)/);
    if (m) names.add(m[1]);
    else if ((m = line.match(/^(?:const|let|var)\s*[{[]([^}\]=]*)[}\]]\s*=/))) m[1].split(",").forEach((n) => names.add(n.split(":").pop().trim()));
  }
  for (const n of names) { if (seen.has(n)) dup.push(`${n}: ${seen.get(n)} y ${f}`); else seen.set(n, f); }
}
if (dup.length) { console.log("FAIL declaraciones globales duplicadas:\n  " + dup.join("\n  ")); process.exit(1); }
console.log(`PASS sin declaraciones globales duplicadas (${files.length} scripts, ${seen.size} nombres)`);
