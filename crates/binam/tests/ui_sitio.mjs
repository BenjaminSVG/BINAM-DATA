import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const { chromium } = createRequire(process.env.PW_FROM || import.meta.url)("playwright-core");
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: "<!doctype html><body></body>" }));
  await page.goto("http://localhost/");
  await page.evaluate(() => {
    window.ACT = { publicarEnCarpeta: () => { window.shared = true; } };
    window.S = { serial: 7, report: { sensitivity: "Confidencial" } };
    window.GDX = { dirty: { on: false } };
    window.REPORT_REPLACER = null;
    window.tr = (s, value = "") => s.replace("{0}", value);
    window.nloc = n => n.toFixed(2);
    window.calls = [];
    window.availability = { estado: "ok", workflow: true };
    window.api = async (method, path, data) => {
      calls.push({ method, path, data });
      if (path.endsWith("/estado")) return availability;
      if (path.endsWith("/publicar")) {
        window.availability = { ...availability, activo: true, repo: data.repo, caduca: data.caduca };
        return { url: "https://ana.github.io/ventas/", caduca: data.caduca };
      }
      return {};
    };
    window.fetch = async (path, options) => {
      calls.push({ path, data: JSON.parse(options.body) });
      return new Response(new Blob(["zip"], { type: "application/zip" }));
    };
    window.h = (tag, attrs = {}, ...children) => {
      const node = document.createElement(tag);
      for (const [key, value] of Object.entries(attrs)) {
        if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
        else node.setAttribute(key, value);
      }
      children.flat().filter(item => item != null && item !== false).forEach(item => node.append(item));
      return node;
    };
  });
  for (const name of ["dialogos.js", "vivo/cifrado.js", "sitio.js"]) {
    await page.addScriptTag({ path: fileURLToPath(new URL("../web/" + name, import.meta.url)) });
  }

  const button = name => page.getByRole("button", { name, exact: true });
  await page.evaluate(() => ACT.publish());
  assert.equal(await button("Sitio web (GitHub)").count(), 0);
  await button("Carpeta compartida").click();
  assert.equal(await page.evaluate(() => shared), true);

  /* ---------- cifrado: ida y vuelta, contraseña mala, datos manipulados y parámetros fuera de rango ---------- */
  const crypt = await page.evaluate(async () => {
    const box = await CIFRADO.sellar("texto MARCA-secreto ñ", "clave correcta de prueba");
    const again = await CIFRADO.sellar("texto MARCA-secreto ñ", "clave correcta de prueba");
    const opens = async (b, p = "clave correcta de prueba") => CIFRADO.abrir(b, p).then(() => true, () => false);
    const flip = (s) => (s[0] === "A" ? "B" : "A") + s.slice(1);
    const tampered = {};
    for (const [key, value] of Object.entries({
      ct: flip(box.ct), iv: flip(box.iv), salt: flip(box.salt), iter: box.iter + 1, v: 2, cipher: "AES-128-GCM", kdf: "PBKDF2-SHA1",
    })) tampered[key] = await opens({ ...box, [key]: value });
    const range = [{ iter: 1000 }, { iter: 6e8 }, { salt: "AAAA" }, { iv: "AAAA" }, { extra: 1 }].map((change) => {
      try { CIFRADO.revisar({ ...box, ...change }); return true; } catch { return false; }
    });
    return {
      box, plain: await CIFRADO.abrir(box, "clave correcta de prueba"), wrong: await opens(box, "otra clave distinta"), tampered, range,
      fresh: box.salt !== again.salt && box.iv !== again.iv && box.ct !== again.ct,
      keys: Array.from({ length: 200 }, () => CIFRADO.generar()),
      obvious: ["aaaaaaaaaaaa", "123456789012", "password1234", "contraseña123", "qwertyuiop12", "abcabcabcabc"].filter((p) => !CIFRADO.obvia(p)),
      good: CIFRADO.obvia("tres gatos en el tejado rojo"),
    };
  });
  assert.equal(crypt.plain, "texto MARCA-secreto ñ");
  assert.ok(!JSON.stringify(crypt.box).includes("MARCA"));
  assert.equal(crypt.box.iter, 600000);
  assert.equal(crypt.wrong, false);
  assert.deepEqual(Object.values(crypt.tampered), Array(7).fill(false));
  assert.deepEqual(crypt.range, Array(5).fill(false));
  assert.equal(crypt.fresh, true);
  assert.ok(crypt.keys.every((key) => /^([2-9a-hjkmnp-z]{5}-){3}[2-9a-hjkmnp-z]{5}$/.test(key)));
  assert.equal(new Set(crypt.keys).size, 200);
  assert.deepEqual(crypt.obvious, []);
  assert.equal(crypt.good, false);

  await page.evaluate(() => {
    window.VIVO = { sitio: async () => ({
      avisos: ["Aviso del generador"], paginas: 1, estados: 1, bytes: 100,
      sellar: async (password) => [{ name: "index.html", data: "ventas" },
        { name: "data.json", data: JSON.stringify(await CIFRADO.sellar('{"titulo":"MARCA-informe"}', password)) }],
    }) };
    ACT.publish();
  });
  await button("Sitio web (GitHub)").click();
  await page.getByText("Aviso del generador").waitFor();
  await page.locator("#sitio-repo").fill("ventas");
  assert.equal(await button("Publicar").isDisabled(), true);
  await page.locator("#sitio-publico").check();
  assert.equal(await button("Publicar").isDisabled(), true);
  await page.locator("#sitio-confidencial").check();
  // contraseña propia: corta, obvia o sin repetir no deja publicar ni guardar
  const password = await page.locator("#clave-generada").inputValue();
  await page.locator("#clave-manual").check();
  for (const [first, second, reason] of [
    ["corta", "corta", "al menos 12"], ["password1234", "password1234", "demasiado fácil"], ["tres gatos en el tejado", "otra cosa distinta", "no coinciden"],
  ]) {
    await page.locator("#clave-propia").fill(first);
    await page.locator("#clave-repetir").fill(second);
    await page.locator("#clave-estado").getByText(reason, { exact: false }).waitFor();
    assert.equal(await button("Publicar").isDisabled(), true);
    assert.equal(await button("Guardar sitio como ZIP").isDisabled(), true);
  }
  await page.locator("#clave-manual").uncheck();
  const expiry = page.locator("#sitio-caducidad");
  assert.equal(await expiry.inputValue(), "604800");
  const before = Math.floor(Date.now() / 1000);
  await button("Publicar").click();
  await page.getByRole("link", { name: "Abrir" }).waitFor();
  const request = await page.evaluate(() => calls.find(call => call.path.endsWith("/publicar")).data);
  assert.deepEqual({ ...request, archivos: request.archivos.map((file) => file.name) }, {
    serial: 7, repo: "ventas", publico: true, confidencial: true, caduca: request.caduca, archivos: ["index.html", "data.json"],
  });
  const sealed = JSON.parse(Buffer.from(request.archivos[1].data, "base64").toString("utf8"));
  assert.equal(await page.evaluate(([box, key]) => CIFRADO.abrir(box, key), [sealed, password]), '{"titulo":"MARCA-informe"}');
  const sent = await page.evaluate(() => JSON.stringify(calls));
  assert.ok(!sent.includes(password), "la contraseña no sale del diálogo");
  assert.ok(!sent.includes("MARCA") && !sent.includes(Buffer.from("MARCA").toString("base64")));
  assert.equal(await page.evaluate(() => Object.keys(localStorage).some((key) => /clave|password/i.test(key))), false);
  assert.ok(request.caduca >= before + 604800 && request.caduca <= Math.floor(Date.now() / 1000) + 604800);
  await page.getByText("Caducidad de la publicación:", { exact: false }).waitFor();
  await expiry.selectOption("custom");
  assert.equal(await button("Publicar").isDisabled(), true);
  await page.locator("#sitio-fecha").fill("2099-04-20T15:00");
  assert.equal(await button("Publicar").isEnabled(), true);
  await button("Publicar").click();
  await page.waitForFunction(() => calls.filter(call => call.path.endsWith("/publicar")).length === 2);
  assert.equal(await page.evaluate(() => calls.filter(call => call.path.endsWith("/publicar")).at(-1).data.caduca),
    new Date("2099-04-20T15:00").getTime() / 1000);
  await button("Dejar de publicar").click();
  await page.getByText("el repositorio pasará a privado", { exact: false }).waitFor();
  await page.getByRole("dialog").last().getByRole("button", { name: "Dejar de publicar" }).click();
  await page.getByText("Sitio desactivado.").waitFor();
  await button("Cerrar").click();

  await page.evaluate(() => { window.availability = { estado: "ok", workflow: false }; ACT.publish(); });
  await button("Sitio web (GitHub)").click();
  await page.getByText("gh auth refresh -s workflow", { exact: false }).waitFor();
  await page.locator("#sitio-repo").fill("ventas");
  await page.locator("#sitio-publico").check();
  await page.locator("#sitio-confidencial").check();
  assert.equal(await button("Publicar").isDisabled(), true);
  assert.equal(await expiry.locator('option[value="604800"]').isDisabled(), true);
  await expiry.selectOption("none");
  await button("Publicar").click();
  await page.getByText("Publicación sin límite de tiempo.").waitFor();
  assert.equal(await page.evaluate(() => calls.filter(call => call.path.endsWith("/publicar")).at(-1).data.caduca), null);
  await button("Cerrar").click();

  await page.evaluate(() => {
    window.availability = { estado: "ok", workflow: true, activo: false, repo: "ventas", retirado: true, caduca: 1 };
    ACT.publish();
  });
  await button("Sitio web (GitHub)").click();
  await page.getByText("El informe caducó y se retiró el sitio.").waitFor();
  await page.getByText("Caducidad de la publicación:", { exact: false }).waitFor();
  assert.equal(await button("Dejar de publicar").isVisible(), false);
  await button("Cerrar").click();

  for (const estado of ["gh", "sesion", "red"]) {
    await page.evaluate(estado => { window.availability = { estado }; ACT.publish(); }, estado);
    await button("Sitio web (GitHub)").click();
    await page.getByText("Aviso del generador").waitFor();
    assert.equal(await button("Publicar").isDisabled(), true);
    const download = page.waitForEvent("download");
    await button("Guardar sitio como ZIP").click();
    assert.equal((await download).suggestedFilename(), "informe.zip");
    await button("Cerrar").click();
  }

  await page.evaluate(() => {
    window.availability = { estado: "ok", oauth: true, workflow: true, activo: true, repo: "ventas" };
    ACT.publish();
  });
  await button("Sitio web (GitHub)").click();
  await button("Dejar de publicar").click();
  const cacheNotice = "GitHub puede seguir mostrando el sitio desde la caché durante unos 10 minutos. Quien ya descargó los datos conserva su copia.";
  await page.getByText("Se eliminará la rama publicada para desactivar el sitio. " + cacheNotice).waitFor();
  await page.getByRole("dialog").last().getByRole("button", { name: "Dejar de publicar" }).click();
  await page.getByText("Rama publicada eliminada. " + cacheNotice).waitFor();
  await button("Cerrar").click();

  await page.evaluate(() => { window.availability = { estado: "sesion", oauth: true }; ACT.publish(); });
  await button("Sitio web (GitHub)").click();
  await page.getByText("Inicia sesión en GitHub desde la barra superior.").waitFor();
  assert.equal(await button("Publicar").isDisabled(), true);
  await button("Cerrar").click();

  await page.evaluate(() => {
    window.$ = (selector, root = document) => root.querySelector(selector);
    window.ico = () => h("span");
    document.body.append(h("button", { id: "btn-signin" }));
    localStorage.setItem("binam.perfil", "Autora local");
    window.githubState = { disponible: true, red: true, usuario: null };
    window.api = async (method, path) => {
      calls.push({ method, path });
      if (path.endsWith("/estado")) return githubState;
      if (path.endsWith("/iniciar")) return { codigo: "ABCD-EFGH", espera_ms: 5000 };
      githubState.usuario = path.endsWith("/consultar") ? "ana" : null;
      return githubState;
    };
  });
  await page.addScriptTag({ path: fileURLToPath(new URL("../web/chrome.js", import.meta.url)) });
  await page.clock.install();
  await page.evaluate(() => ACT.signin());
  const account = page.getByRole("dialog", { name: "Cuenta de GitHub" });
  await account.getByRole("button", { name: "Iniciar sesión" }).click();
  await account.getByText("ABCD-EFGH").waitFor();
  assert.equal(await account.getByRole("link", { name: "Abrir GitHub" }).getAttribute("href"), "https://github.com/login/device");
  assert.equal(await page.evaluate(() => calls.some(call => call.path.endsWith("/consultar"))), false);
  await page.clock.fastForward(5001);
  await account.getByRole("button", { name: "Cerrar sesión" }).click();
  await page.locator("#btn-signin").getByText("Iniciar sesión").waitFor();
  assert.equal(await page.evaluate(() => localProfile()), "Autora local");
  await account.locator(".md-x").click();
  await page.evaluate(() => { githubState.disponible = false; return ACT.signin(); });
  await page.getByRole("dialog", { name: "Perfil local" }).getByRole("textbox").waitFor();
  assert.equal(await page.locator("#perfil-nombre").inputValue(), "Autora local");

  const index = await readFile(new URL("../src/sitio/index.html", import.meta.url), "utf8");
  const report = Buffer.from('<!doctype html><main>Datos del informe</main><script>window.viewerRan = true</script>').toString("base64");
  await page.route("http://localhost/viewer", route => route.fulfill({
    contentType: "text/html",
    body: index.replace("__DEADLINE__", "1700000005").replace("__REPORT__", report),
  }));
  await page.clock.setSystemTime(new Date(1700000000 * 1000));
  await page.goto("http://localhost/viewer");
  await page.getByText("Datos del informe").waitFor();
  assert.equal(await page.evaluate(() => window.viewerRan), true);
  await page.clock.fastForward(6000);
  await page.getByText("Este informe caducó").waitFor();
  assert.equal(await page.getByText("Datos del informe").count(), 0);
  await page.reload();
  await page.getByText("Este informe caducó").waitFor();
  assert.equal(await page.evaluate(() => window.viewerRan), undefined);
  console.log("PASS Publicación web, retirada, ZIP y caducidad del visor verificados con sustitutos.");
} finally {
  await browser.close();
}

