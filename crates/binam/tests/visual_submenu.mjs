import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";

test("el submenú abre al pasar el puntero y sigue disponible mediante clic", () => {
  const source = readFileSync(new URL("../web/interact.js", import.meta.url), "utf8");
  const ix = source.slice(source.indexOf("  IX.closeMenu"), source.indexOf("  /* ---------- actions"));
  const menus = new Set();
  const IX = {};
  runInNewContext(ix, {
    IX, innerWidth: 1000, innerHeight: 1000, setTimeout() {},
    document: { body: { append: (menu) => menus.add(menu) }, querySelectorAll: () => [...menus] },
    h: (tag, attrs, children) => ({
      tag, attrs, children, style: {}, offsetWidth: 100, offsetHeight: 100,
      remove() { menus.delete(this); }, contains() { return false; }, getBoundingClientRect: () => ({ right: 100, top: 0 }),
    }),
  });
  const root = IX.menu(0, 0, [{ t: "Ordenar por", sub: [{ t: "Categoría" }] }]);
  const button = root.children[0];
  button.attrs.onpointerenter?.({ currentTarget: button });
  assert.equal(menus.size, 2);
  button.attrs.onclick({ currentTarget: button });
  assert.equal(menus.size, 2);
});
