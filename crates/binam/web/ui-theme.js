(() => {
  const key = "binam.ui-theme";
  const system = matchMedia("(prefers-color-scheme: dark)");
  const native = window.__BINAM_NATIVE__;
  let preference = native?.uiTheme ?? "system";
  try {
    const saved = localStorage.getItem(key);
    if (["light", "dark", "system"].includes(saved)) preference = saved;
  } catch { /* The choice still works when storage is blocked. */ }

  function applyTheme() {
    document.documentElement.dataset.uiTheme =
      preference === "system" ? (system.matches ? "dark" : "light") : preference;
  }

  applyTheme();
  system.addEventListener("change", applyTheme);
  document.addEventListener("DOMContentLoaded", () => {
    const button = document.getElementById("ui-theme-button");
    const options = document.getElementById("ui-theme-options");
    options.querySelector(`[value="${preference}"]`).checked = true;
    options.addEventListener("beforetoggle", (event) => {
      if (event.newState !== "open") return;
      const anchor = button.getBoundingClientRect();
      options.style.top = `${anchor.bottom + 4}px`;
      options.style.right = `${document.documentElement.clientWidth - anchor.right}px`;
    });
    options.addEventListener("change", (event) => {
      preference = event.target.value;
      try { localStorage.setItem(key, preference); } catch { /* storage blocked */ }
      if (native?.uiTheme) {
        native.uiTheme = preference;
        window.ipc.postMessage(JSON.stringify({ op: "uiTheme", value: preference }));
      }
      applyTheme();
    });
  });
})();
