"use strict";

/* Opciones > Script de R y Creación de scripts de Python (textos medidos en Desktop 2.160, notes/46 §1).
   Contrato del motor (notes/45): GET/PUT /api/scripting/settings y POST /api/scripting/detect.
   Los cambios se envían al servidor al producirse (como Seguridad/Red); el IDE y la ubicación
   temporal no tienen contrato: se guardan solo en este equipo y se avisa de que no se aplican. */
(() => {
  const SETTINGS = "/api/scripting/settings";
  const DETECT = "/api/scripting/detect";
  const OTROS = "Otros";
  const LS_KEY = "binam.options_script";

  const LANGS = {
    r: {
      cat: "Script de R", title: "Opciones de script de R", key: "r",
      intro: "Para elegir un directorio raíz para R, seleccione una instalación de R que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta la ubicación que quiera.",
      detectedLabel: "Directorios detectados de inicio R:", rootLabel: "Establezca un directorio raíz para R:",
      installLabel: "Cómo instalar R",
      ideIntro: "Para elegir el entorno de desarrollo integrado (IDE) de R que Binam Data debe iniciar, seleccione un IDE que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta otro IDE de la máquina.",
      ideLabel: "IDE de R detectados:", ideDefault: "Programa predeterminado del SO para archivos .R",
      ideInfoLabel: "Más información sobre los IDE de R",
      enableLabel: "Habilitar la ejecución de scripts de R",
      note: "los objetos visuales personalizados de R instalan paquetes adicionales automáticamente",
    },
    py: {
      cat: "Creación de scripts de Python", title: "Opciones de script de Python", key: "python",
      intro: "Para elegir un directorio raíz para Python, seleccione una instalación de Python que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta la ubicación que quiera.",
      detectedLabel: "Directorios raíz de Python detectados:", rootLabel: "Establezca un directorio raíz para Python:",
      installLabel: "Cómo instalar Python",
      ideIntro: "Para elegir el entorno de desarrollo integrado (IDE) de Python que Binam Data debe iniciar, seleccione un IDE que se haya detectado en la lista desplegable, o bien seleccione Otros y navegue hasta otro IDE de la máquina.",
      ideLabel: "IDE de Python detectados:", ideDefault: "Programa predeterminado del SO para archivos .PY",
      ideInfoLabel: "Más información sobre los IDE de Python",
      enableLabel: "Habilitar la ejecución de scripts de Python",
      note: "los objetos visuales personalizados de Python instalan paquetes adicionales automáticamente",
    },
  };

  let local = {};
  try { local = JSON.parse(localStorage.getItem(LS_KEY) || "{}") || {}; } catch { /* storage blocked */ }
  const saveLocal = () => { try { localStorage.setItem(LS_KEY, JSON.stringify(local)); } catch { /* storage blocked */ } };

  /* Confirmación con el aviso `warning` que devuelve GET /api/scripting/settings (obligatorio antes de activar). */
  function confirmExec(warning, onOk, onCancel) {
    const cancel = h("button", { type: "button", onclick: () => { dialog.close(); onCancel && onCancel(); } }, "Cancelar");
    const accept = h("button", {
      class: "primary", type: "button", id: "os-confirm", onclick: async () => {
        accept.disabled = true;
        try { await onOk(); dialog.close(); }
        catch (e) { accept.disabled = false; toast(e.message, true); }
      },
    }, "Confirmar");
    const dialog = h("dialog", { id: "os-exec-confirm", "aria-label": "Confirmar ejecución de scripts" },
      h("h2", {}, "Confirmar ejecución de scripts"), h("p", {}, warning || "Ejecutará código arbitrario con tus permisos y puede acceder a la red y a tus archivos."), h("div", { class: "md-f" }, cancel, accept));
    dialog.addEventListener("keydown", (e) => { if (e.key === "Escape") e.stopPropagation(); });
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    cancel.focus();
  }

  function infoDialog(title, text) {
    if (typeof ACT !== "undefined" && ACT.notice) { ACT.notice(title, text); return; }
    const dialog = h("dialog", { "aria-label": title }, h("h2", {}, title), h("p", {}, text),
      h("div", { class: "md-f" }, h("button", { class: "primary", onclick: () => dialog.close() }, "Aceptar")));
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog); dialog.showModal();
  }

  /* «Examinar»: el puente nativo de Guardar como/Abrir si existe; si no, un cuadro con campo de ruta. */
  const NATV = () => window.__BINAM_NATIVE__;
  async function pickFolder(current, done) {
    if (NATV()) {
      try { const r = await NATV().call("pickfolder", {}); if (r && r.path) done(r.path); } catch (e) { toast(e.message, true); }
      return;
    }
    const input = h("input", { type: "text", value: current || "", placeholder: "C:\\ruta\\de\\la\\carpeta", style: "width:100%", "aria-label": "Carpeta" });
    const dialog = h("dialog", { "aria-label": "Buscar carpeta" },
      h("h2", {}, "Buscar carpeta"),
      h("div", { class: "op-row" }, input),
      h("div", { class: "md-f" },
        h("button", { onclick: () => dialog.close() }, "Cancelar"),
        h("button", {
          class: "primary", onclick: () => {
            const v = input.value.trim();
            if (!v) { input.focus(); return; }
            dialog.close(); done(v);
          },
        }, "Aceptar")));
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog); dialog.showModal(); input.focus(); input.select();
  }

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
    const rootSel = h("select", { id: "os-root-" + cfg.key, "aria-label": cfg.detectedLabel.replace(/:$/, "") }, h("option", { value: OTROS }, OTROS));
    const rootIn = h("input", { type: "text", id: "os-rootin-" + cfg.key, "aria-label": cfg.rootLabel.replace(/:$/, ""), placeholder: "C:\\…" });
    const rootRow = h("div", { id: "os-rootrow-" + cfg.key, hidden: true },
      fieldRow(cfg.rootLabel, h("span", {}, rootIn, " ", h("button", { type: "button", id: "os-browse-" + cfg.key, onclick: () => pickFolder(rootIn.value, (p) => { rootIn.value = p; rootIn.dispatchEvent(new Event("change")); }) }, "Examinar"))));
    const ideSaved = local[cfg.key + "Ide"] || "";
    const ideSel = h("select", { id: "os-ide-" + cfg.key, "aria-label": cfg.ideLabel.replace(/:$/, "") },
      h("option", { value: cfg.ideDefault, selected: !ideSaved || ideSaved === cfg.ideDefault }, cfg.ideDefault),
      ...(ideSaved && ideSaved !== cfg.ideDefault ? [h("option", { value: ideSaved, selected: true }, ideSaved)] : []),
      h("option", { value: OTROS, selected: ideSaved === OTROS }, OTROS));
    const ideInEl = h("input", { type: "text", id: "os-idein-" + cfg.key, placeholder: "C:\\…\\ide.exe", style: "width:16em" });
    const ideRow = h("div", { id: "os-iderow-" + cfg.key, hidden: true },
      fieldRow("Programa o script del IDE", h("span", {}, ideInEl, " ",
        h("button", { type: "button", id: "os-idebrowse-" + cfg.key, onclick: () => pickFolder("", (p) => { ideInEl.value = p; ideInEl.dispatchEvent(new Event("change")); }) }, "Examinar"))));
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
      if (!home) { toast("Escribe o elige el directorio del intérprete.", true); revert(); return; }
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

    ideSel.addEventListener("change", () => {
      if (ideSel.value === OTROS) { ideRow.hidden = false; return; }
      ideRow.hidden = true;
      if (ideSel.value !== cfg.ideDefault) { local[cfg.key + "Ide"] = ideSel.value; }
      else { delete local[cfg.key + "Ide"]; }
      saveLocal();
    });
    ideInEl.addEventListener("change", () => {
      const v = ideInEl.value.trim();
      if (!v) return;
      local[cfg.key + "Ide"] = v; saveLocal();
      if (![...ideSel.options].some((o) => o.value === v)) ideSel.add(h("option", { value: v }, v));
      ideSel.value = v; ideRow.hidden = true;
    });

    en.addEventListener("change", async () => {
      if (!en.checked) {
        try { await put({ [cfg.key]: { enabled: false } }); }
        catch (e) { toast(e.message, true); en.checked = true; }
        return;
      }
      const home = effectiveHome();
      if (!home) { toast("Selecciona primero el directorio raíz del intérprete.", true); en.checked = false; return; }
      askExec(async () => {
        await put({ [cfg.key]: { enabled: true, home }, confirm_script_exec: true });
      }, () => { en.checked = false; });
    });

    sec.replaceChildren(
      optionSwitch(cfg.enableLabel, en),
      h("p", { class: "muted" }, "Binam Data ejecuta los scripts con el intérprete elegido, con tus permisos. La ejecución está desactivada por defecto."),
      h("p", {}, cfg.intro),
      row(cfg.detectedLabel, rootSel),
      rootRow,
      linkBtn(cfg.installLabel, () => infoDialog(cfg.installLabel, `Binam Data no instala ${cfg.key === "r" ? "R" : "Python"} por su cuenta. Instálalo desde su distribuidor oficial y vuelve a abrir esta página: Binam Data detecta las instalaciones al mostrarla.`)),
      h("p", {}, cfg.ideIntro),
      row(cfg.ideLabel, ideSel),
      ideRow,
      linkBtn(cfg.ideInfoLabel, () => infoDialog(cfg.ideInfoLabel, "Binam Data aún no inicia editores externos ni lista los IDE detectados: la elección se guarda en este equipo, por defecto «" + cfg.ideDefault + "».")),
      linkBtn("Cambiar la ubicación de almacenamiento temporal", () => infoDialog("Cambiar la ubicación de almacenamiento temporal", "Binam Data usa su propia carpeta temporal para los scripts y no permite cambiarla desde Opciones.")),
      h("p", { class: "muted" }, "La elección de IDE y la ubicación temporal se guardan en este equipo; Binam Data aún no las aplica."),
      h("p", { class: "muted" }, `Nota: En ocasiones, ${cfg.note}. Para que estos paquetes puedan funcionar, el nombre de la carpeta de almacenamiento temporal debe estar escrito en caracteres latinos (letras del alfabeto inglés).`),
      h("p", { id: "os-state-" + cfg.key, class: "muted", role: "status" }, "Cargando…"));

    (async () => {
      try {
        const [s, d] = await Promise.all([api("GET", SETTINGS), api("POST", DETECT)]);
        state.settings = s; state.detect = (d && d[cfg.key]) || [];
        // opciones del desplegable: solo los detectados + Otros; un home propio va por «Otros» y el campo
        const homes = state.detect.map((x) => x.home);
        rootSel.replaceChildren(...homes.map((hh) => h("option", { value: hh, title: (state.detect.find((x) => x.home === hh) || {}).version || "" }, hh)), h("option", { value: OTROS }, OTROS));
        sync();
        const st = $(`#os-state-${cfg.key}`); if (st) st.textContent = "";
      } catch (e) {
        const st = $(`#os-state-${cfg.key}`);
        if (st) { st.textContent = "No se pudo leer la configuración de scripts: " + e.message; st.className = "md-err"; }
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
