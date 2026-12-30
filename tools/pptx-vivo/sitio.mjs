// Genera tools/pptx-vivo/sitio-complemento: la página del complemento de PowerPoint, sin ningún dato (los lleva cada .pptx).
// Es lo que se publica en la dirección de manifest.xml. Uso: node tools/pptx-vivo/sitio.mjs [carpeta]
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const web = path.join(here, "../../crates/binam/web");
const out = path.resolve(process.argv[2] || path.join(here, "sitio-complemento"));

// viewer.js, cargado fuera del visor, solo define la lista de archivos y cómo se escribe index.html
const ctx = { window: {}, document: { documentElement: { hasAttribute: () => false } } };
vm.runInNewContext(fs.readFileSync(path.join(web, "vivo/viewer.js"), "utf8"), ctx);
const lib = ctx.window.VIVOLIB;
const index = fs.readFileSync(path.join(web, "index.html"), "utf8").replace("{{BINAM_LOCALE}}", "");

fs.rmSync(out, { recursive: true, force: true });
for (const name of lib.FILES) {
  fs.mkdirSync(path.dirname(path.join(out, name)), { recursive: true });
  fs.copyFileSync(path.join(web, name), path.join(out, name));
}
fs.writeFileSync(path.join(out, "index.html"), lib.shell(index, { addin: true }));
fs.copyFileSync(path.join(here, "manifest.xml"), path.join(out, "manifest.xml"));
console.log("Escrito " + out);
