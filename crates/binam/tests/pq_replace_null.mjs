import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const source = readFileSync(new URL("../web/pq.js", import.meta.url), "utf8");
const templates = JSON.parse(readFileSync(new URL("../web/pq-cleanup.json", import.meta.url), "utf8"));
const render = source.match(/^const pqClean = .*$/m)[0];
function replace(f, r, numeric = false) {
  const literals = source.slice(source.indexOf("const mStr ="), source.indexOf("const isNum =")) + source.match(/^const isNum = .*$/m)[0];
  const action = source.slice(source.indexOf("  async replaceVals()"), source.indexOf("  async replaceErrors()"));
  return runInNewContext(literals + "\n" + render + "\n({" + action + "}).replaceVals()", {
    PQ_CLEAN_TEMPLATES: templates, tr: (text) => text,
    needCols: () => ["Col"], colNames: () => ["Col"], tyKey: () => "type",
    isNumKey: () => numeric, colKind: () => "text", PQ: {}, inp: () => ({ addEventListener() {} }),
    chk: () => ({ box: { addEventListener() {} } }), sel: () => ({ addEventListener() {} }),
    h() {}, frow() {}, advFold() {}, pqDlg: async () => ({ f, r }),
    addStep: (_, render) => render("Source"),
  });
}

test("el literal null representa un valor nulo y entre comillas representa texto", async () => {
  assert.equal(await replace("null", "Sin valor"), 'Table.ReplaceValue(Source, null, "Sin valor", Replacer.ReplaceValue, {"Col"})');
  assert.equal(await replace("", "Sin valor"), await replace("null", "Sin valor"));
  assert.equal(await replace('"null"', "null"), 'Table.ReplaceValue(Source, "null", null, Replacer.ReplaceValue, {"Col"})');
  assert.equal(await replace("1", "null", true), 'Table.ReplaceValue(Source, 1, null, Replacer.ReplaceValue, {"Col"})');
});
