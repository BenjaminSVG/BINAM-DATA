(() => {
  const splash = document.getElementById("startup-splash");
  const started = performance.now();
  let ready = false;
  // En el escritorio, la ventana pequeña de carga pasa a su tamaño normal.
  function expand() {
    if (ready) return;
    ready = true;
    if (window.__BINAM_NATIVE__) window.ipc?.postMessage(JSON.stringify({ op: "ready" }));
  }
  function remove() {
    expand();
    clearTimeout(deadline);
    splash.remove();
  }
  const deadline = setTimeout(remove, 8000);

  document.addEventListener("binam:startup-settled", () => {
    if (navigator.webdriver) {
      remove();
      return;
    }
    requestAnimationFrame(() => requestAnimationFrame(() => {
      setTimeout(() => {
        expand();
        if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
          remove();
          return;
        }
        splash.addEventListener("transitionend", remove, { once: true });
        splash.classList.add("leaving");
      }, Math.max(0, 700 - (performance.now() - started)));
    }));
  }, { once: true });
})();
