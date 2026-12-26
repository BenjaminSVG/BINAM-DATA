// El error de red de SQL Server se lee en español y queda a la vista: `node --test crates/binam/tests/sql_hint.mjs`
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const src = readFileSync(new URL("../web/getdata.js", import.meta.url), "utf8");

test("el error en español indica dónde permitir la conexión y queda a la vista", () => {
  const hint = new Function("return " + src.match(/const hint = (.*);\r?\n/)[1])();
  const where = " Puedes permitirlo aquí o en Opciones > Seguridad.";
  assert.equal(hint(new Error("SQL Server network access is disabled.")), "El acceso de red a SQL Server está desactivado." + where);
  assert.equal(hint(new Error("Network permission is required for srv;db.")), "Falta el permiso de red para srv;db." + where);
  assert.equal(hint(new Error("otro fallo")), "otro fallo");
  assert.match(src, /stat\.textContent = hint\(e\);[\s\S]*?stat\.scrollIntoView\(/);
});
