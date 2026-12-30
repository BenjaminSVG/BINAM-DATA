"use strict";

/* Opciones > Script de R y Creación de scripts de Python (textos medidos en Desktop 2.160, notes/46 §1).
   Contrato del motor (notes/45): GET/PUT /api/scripting/settings y POST /api/scripting/detect.
   Los cambios se envían al servidor al producirse (como Seguridad/Red). La elección de IDE y la ubicación
   temporal se omiten hasta que Binam Data las aplique (docs/PLAN-OPCIONES.md, lote 7). */
(() => {
  const SETTINGS = "/api/scripting/settings";
  const DETECT = "/api/scripting/detect";
  const OTROS = "Otros";

  const LANGS = {
    r: {
      cat: "Script de R", title: tr("Opciones de script de R"), key: "r",
      intro: tr("Para elegir un directorio raíz para R, seleccione una instalación de R que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta la ubicación que quiera."),
      detectedLabel: tr("Directorios detectados de inicio R:"), rootLabel: tr("Establezca un directorio raíz para R:"),
      installLabel: tr("Cómo instalar R"),
      enableLabel: tr("Habilitar la ejecución de scripts de R"),
    },
    py: {
      cat: "Creación de scripts de Python", title: tr("Opciones de script de Python"), key: "python",
      intro: tr("Para elegir un directorio raíz para Python, seleccione una instalación de Python que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta la ubicación que quiera."),
      detectedLabel: tr("Directorios raíz de Python detectados:"), rootLabel: tr("Establezca un directorio raíz para Python:"),
      installLabel: tr("Cómo instalar Python"),
      enableLabel: tr("Habilitar la ejecución de scripts de Python"),
    },
  };

  /* Confirmación con el aviso `warning` que devuelve GET /api/scripting/settings (obligatorio antes de activar). */
  function confirmExec(warning, onOk, onCancel) {
    const cancel = h("button", { type: "button", onclick: () => { dialog.close(); onCancel && onCancel(); } }, tr("Cancelar"));
    const accept = h("button", {
      class: "primary", type: "button", id: "os-confirm", onclick: async () => {
        accept.disabled = true;
        try { await onOk(); dialog.close(); }
        catch (e) { accept.disabled = false; toast(e.message, true); }
      },
    }, tr("Confirmar"));
    const dialog = h("dialog", { id: "os-exec-confirm", "aria-label": tr("Confirmar ejecución de scripts") },
      h("h2", {}, tr("Confirmar ejecución de scripts")), h("p", {}, warning || tr("Ejecutará código arbitrario con tus permisos y puede acceder a la red y a tus archivos.")), h("div", { class: "md-f" }, cancel, accept));
    dialog.addEventListener("keydown", (e) => { if (e.key === "Escape") e.stopPropagation(); });
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    cancel.focus();
  }

  function infoDialog(title, text) {
    if (typeof ACT !== "undefined" && ACT.notice) { ACT.notice(title, text); return; }
    const dialog = h("dialog", { "aria-label": title }, h("h2", {}, title), h("p", {}, text),
      h("div", { class: "md-f" }, h("button", { class: "primary", onclick: () => dialog.close() }, tr("Aceptar"))));
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog); dialog.showModal();
  }

  /* «Examinar»: el puente nativo de Guardar como/Abrir si existe; si no, un cuadro con campo de ruta. */
  const NATV = () => window.__BINAM_NATIVE__;
  async function pickFolder(current, done, cancel = () => {}) {
    if (NATV()) {
      try { const r = await NATV().call("pickfolder", {}); if (r && r.path) done(r.path); else cancel(); } catch (e) { toast(e.message, true); cancel(); }
      return;
    }
    let aceptado = false;
        const input = h("input", { type: "text", value: current || "", placeholder: tr("C:\\ruta\\de\\la\\carpeta"), style: "width:100%", "aria-label": tr("Carpeta") });
    const dialog = h("dialog", { "aria-label": tr("Buscar carpeta") },
      h("h2", {}, tr("Buscar carpeta")),
      h("div", { class: "op-row" }, input),
      h("div", { class: "md-f" },
        h("button", { onclick: () => dialog.close() }, tr("Cancelar")),
        h("button", {
          class: "primary", onclick: () => {
            const v = input.value.trim();
            if (!v) { input.focus(); return; }
            aceptado = true; dialog.close(); done(v);
          },
        }, tr("Aceptar"))));
    dialog.addEventListener("close", () => { dialog.remove(); if (!aceptado) cancel(); }, { once: true });
    document.body.append(dialog); dialog.showModal(); input.focus(); input.select();
  }
  window.pickFolder = pickFolder; // compartir.js usa el mismo selector

  function row(labelText, control) {
    return h("label", { class: "op-row" }, labelText, control);
  }
  function fieldRow(labelText, control) {
    return h("div", { class: "op-row" }, h("span", { style: "flex:0 0 16em" }, labelText), control);
  }
  function linkBtn(text, onclick) {
    return h("button", { type: "button", class: "ghost link", style: "padding:2px 0;text-align:left", onclick }, text);
  }

  function buildPage(cfg) {
    const sec = h("div", { id: "optscript-" + cfg.key, class: "op-scripts", "data-lang": cfg.key });
    const en = h("input", { type: "checkbox", id: "os-en-" + cfg.key, "aria-label": cfg.enableLabel });
    const rootSel = h("select", { id: "os-root-" + cfg.key, "aria-label": cfg.detectedLabel.replace(/:$/, "") }, h("option", { value: OTROS }, tr(OTROS)));
    const rootIn = h("input", { type: "text", id: "os-rootin-" + cfg.key, "aria-label": cfg.rootLabel.replace(/:$/, ""), placeholder: "C:\\…" });
    const rootRow = h("div", { id: "os-rootrow-" + cfg.key, hidden: true },
      fieldRow(cfg.rootLabel, h("span", {}, rootIn, " ", h("button", { type: "button", id: "os-browse-" + cfg.key, onclick: () => pickFolder(rootIn.value, (p) => { rootIn.value = p; rootIn.dispatchEvent(new Event("change")); }) }, tr("Examinar")))));
    const state = { settings: null, detect: null, lastHome: null, pendingHome: null, dlg: false };

    const showRootField = () => { rootRow.hidden = rootSel.value !== OTROS; };
    rootSel.addEventListener("change", showRootField);

    const effectiveHome = () => (rootSel.value === OTROS ? rootIn.value.trim() : rootSel.value);

    async function put(body) {
      const r = await api("PUT", SETTINGS, body);
      state.settings = r;
      sync();
      return r;
    }
    function sync() {
      const s = state.settings && state.settings[cfg.key];
      if (s) { state.lastHome = s.home || null; if (!state.dlg) en.checked = !!s.enabled; }
      const home = s && s.home;
      const homes = (state.detect || []).map((x) => x.home);
      if (home && homes.includes(home)) { if (document.activeElement !== rootSel) rootSel.value = home; if (document.activeElement !== rootIn) rootIn.value = ""; }
      else { if (document.activeElement !== rootSel) rootSel.value = OTROS; if (document.activeElement !== rootIn) rootIn.value = home || ""; }
      showRootField();
    }

    /* El mismo home no se reenvía (p. ej. el 'change' que dispara el navegador al salir del campo tras un PUT). */
    async function commitHome(home, revert) {
      if (!home) { toast(tr("Escribe o elige el directorio del intérprete."), true); revert(); return; }
      if (home === (state.lastHome || "") || home === state.pendingHome) return;
      const enabled = !!(state.settings && state.settings[cfg.key] && state.settings[cfg.key].enabled);
      const send = () => put({ [cfg.key]: { home }, ...(enabled ? { confirm_script_exec: true } : {}) });
      if (enabled) { state.pendingHome = home; askExec(send, () => { state.pendingHome = null; revert(); }); }
      else { try { await send(); } catch (e) { toast(e.message, true); revert(); } }
    }
    const revertSel = () => sync();

    /* Confirmación con el aviso del servidor; mientras está abierta, sync() no pisa el interruptor. */
    function askExec(onOk, onCancel) {
      state.dlg = true;
      confirmExec(state.settings && state.settings.warning,
        async () => { try { await onOk(); } finally { state.dlg = false; state.pendingHome = null; } },
        () => { state.dlg = false; state.pendingHome = null; onCancel && onCancel(); });
    }

    rootSel.addEventListener("change", () => {
      if (rootSel.value === OTROS) { showRootField(); return; }
      commitHome(rootSel.value, revertSel);
    });
    rootIn.addEventListener("change", () => commitHome(rootIn.value.trim(), revertSel));
    rootIn.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); rootIn.dispatchEvent(new Event("change")); } });

    en.addEventListener("change", async () => {
      if (!en.checked) {
        try { await put({ [cfg.key]: { enabled: false } }); }
        catch (e) { toast(e.message, true); en.checked = true; }
        return;
      }
      const home = effectiveHome();
      if (!home) { toast(tr("Selecciona primero el directorio raíz del intérprete."), true); en.checked = false; return; }
      askExec(async () => {
        await put({ [cfg.key]: { enabled: true, home }, confirm_script_exec: true });
      }, () => { en.checked = false; });
    });

    sec.replaceChildren(
      optionSwitch(cfg.enableLabel, en),
      h("p", { class: "muted" }, tr("Binam Data ejecuta los scripts con el intérprete elegido, con tus permisos. La ejecución está desactivada por defecto.")),
      h("p", {}, cfg.intro),
      row(cfg.detectedLabel, rootSel),
      rootRow,
      linkBtn(cfg.installLabel, () => infoDialog(cfg.installLabel, tr("Binam Data no instala {0} por su cuenta. Instálalo desde su distribuidor oficial y vuelve a abrir esta página: Binam Data detecta las instalaciones al mostrarla.", cfg.key === "r" ? "R" : "Python"))),
      h("p", { id: "os-state-" + cfg.key, class: "muted", role: "status" }, tr("Cargando…")));

    (async () => {
      try {
        const [s, d] = await Promise.all([api("GET", SETTINGS), api("POST", DETECT)]);
        state.settings = s; state.detect = (d && d[cfg.key]) || [];
        // opciones del desplegable: solo los detectados + Otros; un home propio va por «Otros» y el campo
        const homes = state.detect.map((x) => x.home);
        rootSel.replaceChildren(...homes.map((hh) => h("option", { value: hh, title: (state.detect.find((x) => x.home === hh) || {}).version || "" }, hh)), h("option", { value: OTROS }, tr(OTROS)));
        sync();
        const st = $(`#os-state-${cfg.key}`); if (st) st.textContent = "";
      } catch (e) {
        const st = $(`#os-state-${cfg.key}`);
        if (st) { st.textContent = tr("No se pudo leer la configuración de scripts: ") + e.message; st.className = "md-err"; }
      }
    })();
    return sec;
  }

  function draw() {
    const pane = $(".opbox .op-r");
    const on = $(".opbox .op-c.on");
    if (!pane || !on) return;
    const cfg = Object.values(LANGS).find((l) => l.cat === on.dataset.c);
    if (!cfg) return;
    if ($(".op-scripts", pane)) return; // ya dibujada
    pane.replaceChildren(h("h2", {}, cfg.title), buildPage(cfg));
  }

  new MutationObserver(draw).observe(document.body, { childList: true, subtree: true });
})();
