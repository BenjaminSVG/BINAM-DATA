import { createHash, createPrivateKey, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";

// Vector público de prueba RFC 8032. Esta clave solo se acepta en la compilación de depuración.
const privada = createPrivateKey({
  key: Buffer.from("302e020100300506032b6570042204209d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60", "hex"),
  format: "der",
  type: "pkcs8",
});
const [ruta, version = "0.1.1", fallo = ""] = process.argv.slice(2);
if (!ruta) throw new Error("Uso: node servidor-actualizador-prueba.mjs <setup> [versión] [corte|firma]");
const instalador = readFileSync(ruta);
const contenido = Buffer.from(JSON.stringify({
  esquema: 1, producto: "binam-data", version,
  setup: { tamano: instalador.length, sha256: createHash("sha256").update(instalador).digest("hex") },
  notas: "Versión para la prueba local.",
}));
const firma = sign(null, Buffer.concat([Buffer.from("binam-data-actualizacion-v1\n"), contenido]), privada);
if (fallo === "firma") firma[0] ^= 1;
const sobre = JSON.stringify({ contenido: contenido.toString("base64"), firma: firma.toString("base64") });

createServer((req, res) => {
  console.log(req.method, req.url, req.headers);
  if (req.method === "GET" && req.url === "/latest/download/actualizacion.json") {
    res.end(sobre);
  } else if (req.method === "GET" && req.url === `/download/v${version}/BinamData-Setup.exe`) {
    res.setHeader("Content-Length", instalador.length);
    if (fallo === "corte") {
      res.write(instalador.subarray(0, Math.floor(instalador.length / 2)), () => res.destroy());
    } else {
      res.end(instalador);
    }
  } else {
    res.writeHead(404).end();
  }
}).listen(48765, "127.0.0.1", () => console.log("Servidor de prueba en 127.0.0.1:48765"));
