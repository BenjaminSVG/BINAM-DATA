// Acepta las ventanas propias de confirmar y pedir un texto (como p.on("dialog") con las del navegador).
const vigilar = (texto) => {
  new MutationObserver((ms) => ms.forEach((m) => m.addedNodes.forEach((n) => {
    if (n.nodeType !== 1 || !n.matches("dialog.bd-dlg")) return;
    setTimeout(() => { const i = n.querySelector("input"); if (i && texto) i.value = texto; n.querySelector(".bd-si")?.click(); }, 0);
  }))).observe(document, { childList: true, subtree: true });
};
export const aceptar = async (page, texto = null) => {
  await page.addInitScript(vigilar, texto);
  // si la página ya está cargada, también en ella (algunas suites lo piden después de goto)
  if (page.url() !== "about:blank") await page.evaluate(vigilar, texto);
};
