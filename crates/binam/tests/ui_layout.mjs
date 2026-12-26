// Run through oracle/verify_native.ps1 -Only ui_layout.
import { createRequire } from "node:module";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const { chromium } = createRequire(process.env.PW_FROM || import.meta.url)("playwright-core");
const [url, shots = "D:/obi-build/ui4/shots"] = process.argv.slice(2);
const sizes = [[1024, 768], [1280, 720], [1920, 1080]];
const browser = await chromium.launch({ channel: "msedge", headless: true });
let passed = 0, failed = 0;
function check(ok, message) {
  console.log((ok ? "PASS " : "FAIL ") + message);
  if (ok) passed++;
  else failed++;
}

function inspect(root) {
  const tolerance = 1;
  const scrollable = (value) => ["auto", "scroll"].includes(value);
  const selector = "button,input:not([type=hidden]),select,textarea,a[href],summary,[role=button],[role=tab],[role=switch]";
  const native = "input,select,textarea";
  const visible = (e) => e.getClientRects().length && getComputedStyle(e).visibility === "visible";
  const label = (e) => e.id ? "#" + e.id : [
    e.tagName.toLowerCase(), e.getAttribute("aria-label") || e.getAttribute("title") || e.innerText?.trim().slice(0, 70) || e.className,
  ].join(" ");
  const contains = (a, b) => b.left >= a.left - tolerance && b.right <= a.right + tolerance;
  const issues = new Set();
  const controls = [];
  for (const e of [root, ...root.querySelectorAll("*")]) {
    if (!(e instanceof HTMLElement) || !visible(e)) continue;
    const style = getComputedStyle(e);
    const rect = e.getBoundingClientRect();
    const ellipsis = (node) => getComputedStyle(node).textOverflow === "ellipsis" && !!node.closest("[title]")?.title;
    if (e.clientWidth > 0 && e.scrollWidth > e.clientWidth + tolerance &&
        ["clip", "hidden"].includes(style.overflowX) && !e.matches(native) && !ellipsis(e)) {
      issues.add("desbordamiento " + label(e) + " (" + e.scrollWidth + " > " + e.clientWidth + ")");
    }
    if (!e.matches(selector)) continue;
    if (rect.width <= 0 || rect.height <= 0) issues.add("control sin tamaño " + label(e));
    const parent = e.parentElement;
    const p = parent.getBoundingClientRect(), parentStyle = getComputedStyle(parent);
    const outsideX = !scrollable(parentStyle.overflowX) && !contains(p, rect);
    const outsideY = !scrollable(parentStyle.overflowY) && (rect.top < p.top - tolerance || rect.bottom > p.bottom + tolerance);
    if (outsideX || outsideY) {
      issues.add("control fuera del padre " + label(e) + " / " + label(parent));
    }
    let clip = { left: 0, right: innerWidth, top: 0, bottom: innerHeight };
    for (let ancestor = parent; ancestor; ancestor = ancestor.parentElement) {
      const a = ancestor.getBoundingClientRect(), css = getComputedStyle(ancestor);
      if (css.overflowX !== "visible") clip = { ...clip, left: Math.max(clip.left, a.left), right: Math.min(clip.right, a.right) };
      if (css.overflowY !== "visible") clip = { ...clip, top: Math.max(clip.top, a.top), bottom: Math.min(clip.bottom, a.bottom) };
    }
    controls.push([e, {
      left: Math.max(rect.left, clip.left), right: Math.min(rect.right, clip.right),
      top: Math.max(rect.top, clip.top), bottom: Math.min(rect.bottom, clip.bottom),
    }]);
    if (e.matches(native)) continue;
    const walker = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
    for (let text; (text = walker.nextNode());) {
      if (!text.textContent.trim() || !visible(text.parentElement)) continue;
      const range = document.createRange();
      range.selectNodeContents(text);
      for (const r of range.getClientRects()) {
        const outside = !contains(rect, r) || r.top < rect.top - tolerance || r.bottom > rect.bottom + tolerance;
        if (outside && !ellipsis(text.parentElement)) issues.add("texto de botón cortado " + label(e));
      }
    }
  }
  for (const [i, [a, x]] of controls.entries()) {
    for (const [b, y] of controls.slice(i + 1)) {
      if (a.contains(b) || b.contains(a)) continue;
      if (Math.min(x.right, y.right) - Math.max(x.left, y.left) > tolerance &&
          Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > tolerance) {
        issues.add("controles solapados " + label(a) + " / " + label(b));
      }
    }
  }
  return [...issues];
}

try {
  for (const [width, height] of sizes) {
    const prefix = width + "x" + height;
    const folder = join(shots, "after", prefix);
    await mkdir(folder, { recursive: true });
    const context = await browser.newContext({ viewport: { width, height }, reducedMotion: "reduce", bypassCSP: false });
    try {
      const p = await context.newPage();
      p.setDefaultTimeout(8000);
      const layout = async (name, selector, capture = true) => {
        const root = p.locator(selector);
        await root.waitFor();
        await p.evaluate(() => document.fonts.ready);
        const violations = await root.evaluate(inspect);
        check(!violations.length, prefix + " " + name + (violations.length ? " → " + violations.join(" | ") : ""));
        if (capture) await p.screenshot({ path: join(folder, name + ".png"), animations: "disabled" });
        const previous = await p.evaluateHandle(() => document.activeElement);
        const target = await root.evaluateHandle((el) =>
          [...el.querySelectorAll("button, input, select, textarea, a[href], [tabindex]")].find((e) =>
            e.tabIndex >= 0 && !e.disabled && e.getAttribute("aria-disabled") !== "true" && e.checkVisibility({ checkVisibilityCSS: true })));
        const control = target.asElement();
        if (control) {
          await control.focus();
          await p.keyboard.press("Shift+Tab");
          await p.keyboard.press("Tab");
        }
        const hasFocusRing = !!control && await control.evaluate((e) =>
          e === document.activeElement && e.matches(":focus-visible") && getComputedStyle(e).outlineStyle !== "none");
        await target.dispose();
        await previous.evaluate((e) => e?.focus({ preventScroll: true }));
        await previous.dispose();
        check(hasFocusRing, prefix + " foco visible en " + name);
      };
      const close = async (locator) => {
        await p.keyboard.press("Escape");
        await locator.waitFor({ state: "hidden" });
      };
      const legal = p.locator("dialog.legal-dialog[open]");
      const modal = p.locator(".mdl-modal");
      const tab = (name) => p.locator('#menutabs [data-tab="' + name + '"]').click();
      await p.goto(new URL("?start=1", url).href);
      await layout("banner", "#st-banner");
      await p.locator("#st-banner-go").click();
      await layout("mas-informacion", "dialog.legal-dialog[open]");
      check(await legal.getByRole("button", { name: "Cerrar", exact: true }).evaluate((e) => e === document.activeElement), prefix + " foco inicial del aviso");
      await legal.getByRole("link", { name: "Privacidad", exact: true }).click();
      const stack = p.locator("dialog.legal-dialog[open]");
      await stack.last().getByRole("heading", { name: "Política de privacidad de Binam Data" }).waitFor();
      await close(stack.last().filter({ has: p.getByRole("heading", { name: "Política de privacidad de Binam Data" }) }));
      await legal.getByRole("link", { name: "Licencias", exact: true }).click();
      await stack.last().getByRole("heading", { name: "Avisos de terceros", exact: true }).waitFor();
      await close(stack.last().filter({ has: p.getByRole("heading", { name: "Avisos de terceros", exact: true }) }));
      await close(legal);
      check(await p.locator("#st-banner-go").evaluate((e) => e === document.activeElement), prefix + " Escape devuelve el foco al aviso");
      await p.evaluate(() => START.hide());
      await layout("barra-titulo", ".titlebar", false);
      await layout("barra-pestanas", ".menubar", false);
      await layout("barra-estado", ".statusbar", false);
      await tab("Ayuda");
      await p.locator('#ribbon [data-act="about"]').click();
      await modal.getByText(/^Binam Data Analysis \d/).waitFor();
      await layout("acerca-de", ".mdl-modal");
      await modal.getByRole("button", { name: "Licencias y aviso legal" }).click();
      await legal.getByText("MIT License", { exact: false }).first().waitFor();
      await layout("licencias", "dialog.legal-dialog[open]");
      check(await legal.locator(".legal-copy").evaluate((e) => e.scrollHeight > e.clientHeight), prefix + " licencias con desplazamiento");
      const newTab = p.waitForEvent("popup");
      await legal.getByRole("link", { name: "Abrir documento" }).click();
      const legalPage = await newTab;
      await legalPage.getByText("MIT License", { exact: false }).first().waitFor();
      await legalPage.close();
      await close(legal);
      await modal.getByRole("button", { name: "Privacidad" }).click();
      await legal.getByRole("heading", { name: "Política de privacidad de Binam Data" }).waitFor();
      await layout("privacidad", "dialog.legal-dialog[open]");
      await close(legal);
      await modal.getByRole("button", { name: "Aceptar" }).click();
      await modal.waitFor({ state: "hidden" });

      await p.evaluate(() => ACT.options());
      const pages = [
        "General", "Carga de datos", "Editor de Binam Queries", "DirectQuery", "Script de R", "Creación de scripts de Python",
        "Seguridad", "Privacidad", "Configuración regional", "Actualizaciones", "Uso y datos de diagnóstico", "Asistente IA",
        "Carga de datos ", "Configuración de página", "Configuración de informes", "Seguridad ",
      ];
      await p.locator("#ai-cat").waitFor();
      for (const [index, name] of pages.entries()) {
        await modal.locator(`[data-c="${name}"]`).click();
        const settings = { "Script de R": "#os-en-r", "Creación de scripts de Python": "#os-en-python", Seguridad: "#allow-custom-visuals", "Asistente IA": "#ai-enabled" };
        if (settings[name]) await modal.locator(settings[name]).waitFor();
        await layout("opciones-" + (index + 1), ".mdl-modal .opbox");
        check(await modal.locator('.op-r input[type="checkbox"]:not([role="switch"])').count() === 0, prefix + " interruptores en " + name);
      }
      await modal.locator('[data-c="General"]').click();
      const toggle = modal.getByRole("switch", { name: "Mostrar la barra de estado" });
      const original = await toggle.isChecked();
      await toggle.focus();
      await p.keyboard.press("Tab");
      await p.keyboard.press("Shift+Tab");
      check(await toggle.evaluate((e) => e === document.activeElement && e.matches(":focus-visible") && getComputedStyle(e).outlineStyle !== "none"), prefix + " foco visible de teclado");
      await p.keyboard.press("Space");
      check(await toggle.isChecked() !== original && await modal.getByRole("switch", { name: "Mostrar la barra de estado", checked: !original }).count() === 1, prefix + " Espacio actualiza el estado accesible");
      await p.keyboard.press("Space");
      await close(modal);

      for (const name of ["Inicio", "Insertar", "Modelado", "Diseño", "Ver", "Optimizar", "Ayuda"]) {
        await tab(name);
        await layout("cinta-" + name, "#ribbon");
      }
      await p.evaluate(() => ACT.getdata());
      await layout("obtener-datos", ".mdl-modal");
      await close(modal);
      await p.evaluate(() => { GDX.dirty.on = PQ.dirty = false; return ACT.sample(); });
      await p.locator("#toast.on").waitFor({ state: "hidden" });
      await p.locator('#leftnav [data-view="data"]').click();
      await layout("datos-formula", ".dv-fbar");
      await p.locator(".dv-fbar").evaluate((e) => { e.style.width = "230px"; });
      check(await p.locator(".dv-del").isVisible() && !(await p.locator(".dv-del > span:not(.ico-s)").isVisible()) &&
        await p.locator(".dv-del").getAttribute("title") === "Eliminar tabla", prefix + " eliminar con icono y descripción en barra estrecha");
      await p.locator(".dv-fbar").evaluate((e) => e.style.removeProperty("width"));
      await layout("datos-panel", "#pane-data", false);
      await p.locator('#leftnav [data-view="model"]').click();
      await layout("modelo", "#view-model");
      await p.locator('#leftnav [data-view="report"]').click();
      await p.evaluate(() => { addVisual("column", true); S.vtab = "format"; S.fsub = "visual"; renderViz(); });
      await layout("formato", "#pane-viz");
      await p.evaluate(async () => {
        S.model = await api("POST", "/api/queries", { name: "Vista previa", m: 'let Origen = #table({"Valor"}, {{1}}) in Origen', load: false });
      });
      await p.locator('#leftnav [data-view="pq"]').click();
      await p.locator("#pq-grid, .pq-grid").first().waitFor();
      await layout("power-query-formula", "#pq-fbar");
      await layout("power-query-pestanas", "#pq-tabs", false);
      for (const name of ["Inicio", "Transformar", "Agregar columna", "Vista", "Herramientas", "Ayuda"]) {
        await p.locator('#pq-tabs [data-tab="' + name + '"]').click();
        await layout("power-query-" + name, "#pq-rib");
      }
    } catch (error) {
      check(false, prefix + " " + error.message);
    } finally {
      await context.close();
    }
  }
} finally {
  await browser.close();
}
console.log(`${passed} passed, ${failed} failed`);
process.exitCode = failed ? 1 : 0;
