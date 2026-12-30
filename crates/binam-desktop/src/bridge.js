(() => {
  const pend = new Map(); let n = 0;
  window.__BINAM_NATIVE__ = {
    call: (op, args) => new Promise((res) => { const id = ++n; pend.set(id, res); window.ipc.postMessage(JSON.stringify({ ...args, id, op })); }),
    _r: (id, v) => { const r = pend.get(id); pend.delete(id); if (r) r(v); },
  };
  // WebView2 accelerators are off: Ctrl+P prints (the WebView2 dialog includes "Save as PDF")
  addEventListener("keydown", (e) => {
    if (e.ctrlKey && !e.shiftKey && !e.altKey && (e.key === "p" || e.key === "P")) { e.preventDefault();
      Promise.resolve(window.PROT ? PROT.exportar() : true).then((ok) => { if (ok) window.ipc.postMessage(JSON.stringify({ op: "print" })); });
    }
  }, true);
})();
// no browser context menu (Back/Reload/Save as...) except in text fields; the app draws its own menus
addEventListener("contextmenu", (e) => { if (!/INPUT|TEXTAREA/.test(e.target.tagName)) e.preventDefault(); }, true);
