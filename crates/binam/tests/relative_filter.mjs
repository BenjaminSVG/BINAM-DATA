import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

const source = readFileSync(new URL("../web/m5.js", import.meta.url), "utf8");
const get = (mode, unit, n, year, month, day) => JSON.parse(runInNewContext(
  source.slice(source.indexOf("  const UNITS_ES"), source.indexOf("  function toQ")) +
  "JSON.stringify(relRange(rel, now))",
  { rel: { mode, unit, n }, now: new Date(year, month - 1, day) },
));

test("se puede elegir entre meses móviles y meses de calendario", () => {
  assert.deepEqual(get("last", "rollingMonths", 6, 2026, 12, 24), ["2026-06-24", "2026-12-24"]);
  assert.deepEqual(get("last", "months", 6, 2026, 12, 24), ["2026-06-01", "2026-11-30"]);
  assert.deepEqual(get("last", "rollingMonths", 1, 2024, 3, 31), ["2024-02-29", "2024-03-31"]);
  assert.deepEqual(get("next", "rollingMonths", 1, 2024, 1, 31), ["2024-02-01", "2024-02-29"]);
  assert.deepEqual(get("this", "rollingMonths", 6, 2026, 12, 24), ["2026-12-01", "2026-12-31"]);
});
