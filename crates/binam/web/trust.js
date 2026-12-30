/* Confianza al abrir proyectos (decision 3 de docs/PLAN-PARIDAD.md). Si las consultas M del proyecto leen rutas fuera de su carpeta,
   el servidor responde {status:"pending_confirmation", external_paths} sin abrir ni cargar nada; aqui se muestran las rutas y solo
   «Confirmar» repite la apertura con esa misma lista (el servidor la compara). «Cancelar» no abre nada. Sin rutas externas se abre como siempre. */
(() => {
  const ask = (ext, root, details = {}) => new Promise((res) => {
    const list = h("ul", { id: "trust-list", style: "max-height:220px;overflow:auto;margin:8px 0;padding-left:18px;user-select:text" },
      ext.map((e) => h("li", { class: e.dynamic ? "trust-dyn" : "trust-path", title: e.query + " · " + e.function }, h("code", {}, e.path), h("small", { class: "muted" }, "  (" + e.query + ")" + (e.dynamic ? " · puede leer cualquier archivo" : "")))));
    const m = ACT.dlg(details.executes_code ? tr("Este proyecto ejecuta código") : tr("Este proyecto accede a orígenes externos"), [
      h("p", {}, (details.message && tr(details.message)) || (tr("Confirma solo si confías en los orígenes de este proyecto.") + (root ? tr(" Carpeta del proyecto: {0}", root) : ""))),
      list,
    ], []);
    let done = false;
    const end = (v) => { if (!done) { done = true; mo.disconnect(); m.remove(); res(v); } };
    const cancel = h("button", { class: "primary", id: "trust-cancel", onclick: () => end(false) }, tr("Cancelar"));
    m.querySelector(".md-f").append(h("span", { class: "sp" }), h("button", { id: "trust-ok", onclick: () => end(true) }, details.executes_code ? tr("Autorizar ejecución de código") : tr("Confirmar y cargar datos")), cancel);
    const mo = new MutationObserver(() => { if (!m.isConnected) end(false); }); // Escape o ✕ = cancelar
    mo.observe(document.body, { childList: true });
    cancel.focus();
  });
  const post = async (body) => {
    const r = await fetch("/api/import_pbip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(I18N.lang === "en" && j.error ? engineMessage(j.error) : j.error || r.statusText);
    return j;
  };
  // el documento nuevo sustituye al anterior, incluidas sus consultas sin aplicar, y empieza sin cambios
  const opened = async () => { banner(null); PQ.dirty = false; S.page = 0; S.sel = S.cross = null; await loadAll(); GDX.dirty.on = false; };
  // .pbix con archivos externos: se abre con sus datos guardados, con una franja; el permiso se pide al actualizar
  const banner = (paths) => {
    document.getElementById("trust-franja")?.remove();
    const sh = document.querySelector(".shell");
    if (!paths || !paths.length || !sh) return;
    const bar = h("div", { id: "trust-franja", class: "loadband", role: "status" },
      h("span", { class: "msg", title: paths.join("\n") }, tr("Este informe lee archivos fuera de su carpeta. Ahora se muestran los datos guardados; Binam Data pedirá permiso al actualizar.")),
      h("button", { class: "link", onclick: () => bar.remove() }, tr("Cerrar")));
    sh.before(bar);
  };
  window.TRUST = { ask, banner };
  const api0 = window.api;
  window.api = async function (method, url) {
    try {
      return await api0.apply(this, arguments);
    } catch (error) {
      if (!/Falta permiso para leer archivos externos/.test(String(error && error.message))) throw error;
      const p = await api0("GET", "/api/trust");
      if (p.external_paths) {
        if (!(await ask(p.external || [], p.root, p))) throw new Error(tr("No se leyó ningún archivo externo: se conservan los datos guardados."));
        const r = await api0("POST", "/api/trust", { confirm_paths: p.external_paths });
        if (!r.ok) throw new Error(tr("Las consultas cambiaron mientras se confirmaba. Vuelve a intentarlo."));
      }
      banner(null);
      return api0.apply(this, arguments);
    }
  };
  /* Los .binam / .json también pasan por la confianza del servidor (POST /api/project puede responder
     pending_confirmation): se envuelve openFileText solo para documentos de proyecto; csv/datos y el resto
     de formatos siguen por la cadena original (pbids, pbiviz, csv...). */
  const oft = window.openFileText;
  if (typeof oft === "function") window.openFileText = async (name, text) => {
    const ext = /\.([^.]+)$/.exec(name || "");
    if (!ext || !["json", "binam", "openbi"].includes(ext[1].toLowerCase())) return oft(name, text);
    if (!(await confirmReplace())) return false;
    try {
      const body = JSON.parse(text);
      delete body.root;
      delete body.path;
      delete body.confirm_paths;
      if (/^(?:[A-Za-z]:[\\/]|[\\]{2}|\/)/.test(name)) body.path = name;
      let j = await api("POST", "/api/project", JSON.stringify(body));
      if (j.status === "pending_password") {
        j = await PROT.conContrasena((contrasena) => { body.contrasena = contrasena; return api("POST", "/api/project", JSON.stringify(body)); });
        if (!j) { toast(tr("Apertura cancelada: no se cargó ningún dato")); return false; }
      }
      if (j.status === "pending_confirmation") {
        if (!(await ask(j.external || [], j.root, j))) { toast(tr("Apertura cancelada: no se cargó ningún dato")); return false; }
        body.confirm_paths = j.external_paths;
        j = await api("POST", "/api/project", JSON.stringify(body));
        if (j.status === "pending_confirmation") throw new Error(tr("El proyecto cambió mientras se confirmaba; ábrelo de nuevo"));
      }
      await opened();
      if (/\.(?:binam|openbi)(?:\.json)?$/i.test(name)) projectFile(name);
      toast(tr("Proyecto abierto"));
      return true;
    } catch (e) { toast(e.message, true); return false; }
  };
  window.importPbip = async (path) => {
    if (!(await confirmReplace())) return false;
    toast(tr("Abriendo el proyecto de informe…"));
    try {
      const nativo = NAT();
      const pbix = nativo && /\.pbix$/i.test(path);
      if (pbix) await nativo.call("recordarPbix", { path });
      let r = await post({ path });
      if (r.status === "pending_confirmation") {
        if (!(await ask(r.external || [], r.root, r))) { toast(tr("Apertura cancelada: no se cargó ningún dato")); return false; }
        toast(tr("Abriendo el proyecto de informe…"));
        r = await post({ path, confirm_paths: r.external_paths });
        if (r.status === "pending_confirmation") throw new Error(tr("El proyecto cambió mientras se confirmaba; ábrelo de nuevo"));
      }
      await opened();
      if (pbix && r.ok) S.file = S.confirmOverwrite = path;
      showImportResult(r);
      return true;
    } catch (e) { toast(e.message, true); return false; }
  };
})();
