"use strict";
const titles = { about: tr("Acerca de / About"), license: "Licencia / License", privacy: "Privacidad / Privacy", privacy_es: "Privacidad (ES)", trademarks: "Marcas / Trademarks", third_party: "Terceros / Third party" };
const nav = document.getElementById("nav"), main = document.getElementById("m");
for (const [key, title] of Object.entries(titles)) {
  const link = document.createElement("a");
  link.href = "#" + key;
  link.textContent = title;
  nav.append(link);
}
async function showLegalPage() {
  const requested = location.hash.slice(1);
  const key = Object.hasOwn(titles, requested) ? requested : "about";
  for (const link of nav.children) {
    const active = link.hash === "#" + key;
    link.classList.toggle("on", active);
    if (active) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  const heading = document.createElement("h1");
  heading.textContent = titles[key];
  const copy = document.createElement(key === "about" ? "p" : "pre");
  copy.textContent = tr("Cargando…");
  main.replaceChildren(heading, copy);
  main.scrollTop = 0;
  try {
    const response = await fetch("/legal/" + (key === "about" ? "build" : key));
    if (!response.ok) throw new Error();
    if (key === "about") {
      const { version, build } = await response.json();
      copy.textContent = "Binam Data " + version + (build ? tr(" · Compilación ") + build : "") + " · Licencia MIT";
      const trademark = document.createElement("p");
      trademark.textContent = tr("Power BI es una marca de Microsoft; Binam Data no está afiliado.");
      const providers = document.createElement("p");
      providers.textContent = tr("Tampoco está afiliado a Anthropic ni a otros proveedores de IA, ni respaldado por ellos.");
      copy.after(trademark, providers);
    } else copy.textContent = await response.text();
  } catch {
    copy.textContent = tr("No se pudo cargar el documento.");
  }
}
window.addEventListener("hashchange", showLegalPage);
showLegalPage();
