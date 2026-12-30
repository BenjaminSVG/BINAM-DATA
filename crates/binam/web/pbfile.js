/* Archivos de Power BI: tipos de archivo de Guardar como, Exportar y Abrir.
   Un tipo es { ext, label, ... }; para anadir un formato (p. ej. .pbix) basta registrarlo con PBFILE.addSave / PBFILE.addOpen,
   sin tocar los cuadros de dialogo. Escritura y lectura de los contenedores de Power BI: las hace el servidor (binam-data-convert)
   con la ruta elegida; el cuadro nativo (Desktop) o una ruta escrita (navegador) solo aportan la ruta. */
(() => {
  const NATV = () => window.__BINAM_NATIVE__;
  const dirOf = (p) => p.replace(/[\\/][^\\/]*$/, "");
  const baseOf = (p) => p.replace(/^.*[\\/]/, "");
  const stemOf = (p) => baseOf(p).replace(/\.[^.]+$/, "");
  const extOf = (p) => { const m = /\.([^.\\/]+)$/.exec(p); return m ? m[1].toLowerCase() : ""; };
  const warns = (x) => (x && x.diagnostics || []).filter((d) => d.severity === "warning").length;

  function showSaveWarnings(result) {
    document.getElementById("save-warnings")?.remove();
    const warnings = (result.diagnostics || []).filter((d) => d.severity === "warning");
    if (!warnings.length) return 0;
    const panel = h("details", { id: "save-warnings" },
      h("summary", {}, tr("Avisos de guardado ({0})", warnings.length)),
      h("div", { class: "iw-box" }, h("button", { onclick: () => panel.remove() }, tr("Cerrar avisos")),
        ...warnings.map((d) => h("p", {}, [d.origin?.path, d.message].filter(Boolean).join(" · ")))));
    $(".statusbar").insertBefore(panel, $(".statusbar .st-sp"));
    return warnings.length;
  }

  const P = window.PBFILE = {
    /* Guardar como: el orden es el del cuadro de dialogo (Desktop: .pbix, .pbit, .pbip). save(path, ctx) escribe y devuelve true si guardo.
       .pbix: escribe el servidor (modelo con datos + informe); Abrir .pbix lee los que guarda Binam Data; el DataModel de Desktop usa XPress9 propietario, no se decodifica (decision del usuario 2026-11-30: flujo asistido, docs/GUIA-USUARIO.md) y el servidor responde con los pasos a seguir. */
    saveTypes: [
      { ext: "pbix", label: tr("Archivo de informe (*.pbix)"), async save(path, ctx) {
        const x = await api("POST", "/api/export_pbix", { path, replace: !!ctx.native, description: ctx.description || "" });
        const w = showSaveWarnings(x), sm = x.summary || {};
        toast(`${w ? `Archivo guardado (${w} aviso(s))` : tr("Archivo guardado")}: ${x.pbix} (${sm.tables} tabla(s), ${sm.rows} fila(s))`, !!w);
        return true;
      } },
      { ext: "pbit", label: tr("Archivos de plantilla de informe (*.pbit)"), async save(path, ctx) {
        const x = await api("POST", "/api/export_pbit", { path, replace: !!ctx.native, description: ctx.description || "" });
        const w = showSaveWarnings(x);
        toast(w ? `Plantilla guardada (${w} aviso(s)): ${x.pbit}` : `Plantilla guardada: ${x.pbit}`, !!w);
        return true;
      } },
      { ext: "pbip", label: tr("Archivos de proyecto de informe (*.pbip)"), async save(path) {
        const x = await api("POST", "/api/export_pbip", { dir: dirOf(path), name: stemOf(path) });
        const w = warns(x);
        toast(w ? `PBIP guardado (${w} aviso(s)): ${x.pbip}` : `PBIP guardado: ${x.pbip}`, !!w);
        return true;
      } },
      { ext: "binam", label: tr("Proyecto de Binam Data (*.binam)"), text: true },
    ],
    /* Abrir: exts = extensiones del filtro; open(path|nombre, texto) abre el archivo. soon = formato aun no soportado. */
    openTypes: [
      { label: tr("Todos los archivos de informe (*.pbix;*.pbit;*.pbip)"), exts: ["pbix", "pbit", "pbip", "bim", "binam", "openbi", "json", "csv", "tsv", "txt"], all: true },
      { label: tr("Archivos de informe (*.pbix)"), exts: ["pbix"], path: true }, // el servidor lo lee (/api/import_pbip despacha por extension); soon = avisa «próximamente»
      { label: tr("Archivos de proyecto de informe (*.pbip)"), exts: ["pbip"], path: true },
      { label: tr("Archivos de plantilla de informe (*.pbit)"), exts: ["pbit"], path: true },
      { label: tr("Modelo semántico (model.bim)"), exts: ["bim"], path: true },
      { label: tr("Proyecto de Binam Data (*.binam)"), exts: ["binam", "openbi", "json"] },
      { label: tr("Datos CSV (*.csv)"), exts: ["csv", "tsv", "txt"] },
    ],
    addSave(t, at) { this.saveTypes.splice(at == null ? this.saveTypes.length : at, 0, t); },
    addOpen(t, at) { this.openTypes.splice(at == null ? this.openTypes.length : at, 0, t); },
    /* tipos que lee el servidor desde la ruta (no viajan como texto) */
    isPathType(ext) { return ["pbit", "pbip", "bim", "pbix"].includes(ext) || this.openTypes.some((t) => t.path && t.exts.includes(ext)); },
    pathExts() { return [...new Set(this.openTypes.filter((t) => t.path).flatMap((t) => t.exts).concat(["pbit", "pbip", "bim"]))]; },

    /* guardar en la ruta elegida segun su extension */
    async saveTo(path, ctx = {}) {
      const ext = extOf(path), t = this.saveTypes.find((x) => x.ext === ext);
      if (!t) { toast(tr("Extensión no admitida: .{0}", ext), true); return false; }
      if (!t.save) return false;
      try { if (!await PROT.exportar()) return false; await saveReport(); return await t.save(path, ctx); } catch (e) { toast(e.message, true); return false; }
    },
    /* Archivo > Exportar > Plantilla de Power BI: Desktop pide primero «Descripción de plantilla» (medido) y luego la ruta */
    askDescription() {
      return new Promise((res) => {
        const ta = h("textarea", { id: "pbit-desc", rows: 5, style: "width:100%", "aria-label": tr("Descripción de plantilla") });
        const m = ACT.dlg(tr("Exportar una plantilla"), [h("label", { for: "pbit-desc" }, tr("Descripción de plantilla")), ta], []);
        m.querySelector(".md-f").append(h("span", { class: "sp" }),
          h("button", { class: "primary", id: "pbit-desc-ok", onclick: () => { m.remove(); res(ta.value.trim()); } }, tr("Aceptar")),
          h("button", { id: "pbit-desc-cancel", onclick: () => { m.remove(); res(null); } }, tr("Cancelar")));
        const mo = new MutationObserver(() => { if (!m.isConnected) { mo.disconnect(); res(null); } }); // Escape o ✕ = cancelar
        mo.observe(document.body, { childList: true });
        ta.focus();
      });
    },
    /* Desktop: cuadro nativo con los tipos de archivo; el proyecto de Binam Data lo escribe el propio cuadro */
    async saveAsNative(only, description) {
      // protegido: Guardar como solo ofrece .binam; los demás formatos son exportaciones (menú Exportar), que avisan
      const types = only ? this.saveTypes.filter((t) => only.includes(t.ext)) : this.saveTypes.filter((t) => t.text || !PROT.protegido());
      const name = (S.report?.title || $("#projname").value || "Informe").replace(/[^\w\- áéíóúñÁÉÍÓÚÑ]/g, "") || "Informe";
      const n = name.trim() || "proyecto";
      let text = "";
      // el servidor ya entrega el proyecto como va al disco (cifrado si está protegido): no se retoca aquí
      if (types.some((t) => t.text)) { await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER)); text = JSON.stringify(await api("GET", "/api/project")); }
      const r = await NATV().call("save", { name: n + "." + types[0].ext, text, types: types.map((t) => ({ label: tr(t.label), exts: [t.ext] })), writeExts: types.filter((t) => t.text).map((t) => t.ext) });
      if (!r) return false;
      if (r.written === false) {
        const saved = await this.saveTo(r.path, { native: true, description });
        if (saved && !only && extOf(r.path) === "pbix") {
          await NATV().call("recordarPbix", { path: r.path });
          GDX.dirty.on = false;
          projectFile(r.path, true);
          await borrarCopiaRecuperada().catch((error) => toast(error.message, true));
        }
        return saved;
      }
      GDX.dirty.on = false;
      await borrarCopiaRecuperada().catch((error) => toast(error.message, true));
      projectFile(r.path, true);
      toast(tr("Guardado: {0}", r.path)); return true;
    },
    /* navegador: no hay cuadro de archivos con ruta; se escribe la ruta (solo servidor local) */
    async saveTyped(ext, parent, description) {
      const t = this.saveTypes.find((x) => x.ext === ext);
      if (!t || !t.save) return false;
      const hint = ext === "pbit" ? "C:\\plantillas\\Ventas.pbit" : ext === "pbix" ? "C:\\informes\\Ventas.pbix" : "C:\\proyectos\\Ventas\\Ventas.pbip";
      const note = ext === "pbix" ? "Se crea el archivo .pbix con los datos cargados (tablas, medidas, consultas e informe); no se sobrescribe un archivo existente." : ext === "pbit" ? "Se crea el archivo .pbit (modelo, consultas de Binam Queries e informe, sin datos); no se sobrescribe un archivo existente." : "Se crean .pbip, .SemanticModel y .Report junto a la ruta; no se sobrescribe nada existente. Los datos no se exportan.";
      if (parent) parent.style.display = "none";
      const r = await askPath(t.label.replace(/ \(.*/, ""), tr("Ruta del archivo"), hint, () => ({ el: h("small", { class: "muted" }, note), get: () => null }), [ext]);
      if (parent) parent.style.display = "";
      if (!r || !r.path) return false;
      const p = extOf(r.path) === ext ? r.path : r.path + "." + ext;
      const ok = await this.saveTo(p, { description });
      if (ok && parent) parent.remove();
      return ok;
    },
    /* Abrir: cuadro nativo con los tipos; project containers viajan como ruta, el resto como texto */
    async openNative() {
      const r = await NATV().call("open", { kind: "all", types: this.openTypes.map((t) => ({ label: tr(t.label), exts: t.exts })) });
      if (!r) return false;
      return this.openPicked(r);
    },
    async openPicked(r) {
      const ext = extOf(r.name || r.path || "");
      const t = this.openTypes.find((x) => x.exts.includes(ext) && x.soon);
      if (t) { toast(tr("Los archivos .{0} aún no se pueden abrir en Binam Data (próximamente). Abre un .pbip o una plantilla .pbit.", ext), true); return false; }
      if (r.text != null) return window.openFileText(["binam", "openbi", "json"].includes(ext) && r.path ? r.path : r.name, r.text);
      if (r.path) return window.importPbip(r.path);
      return false;
    },
  };

  /* Guardar como (Desktop) y Abrir pasan por los tipos de archivo de Power BI; sin Desktop se conserva el cuadro del navegador */
  const act = ACT;
  const oldOpen = act.open;
  act.open = () => (NATV() ? P.openNative() : oldOpen && oldOpen());
  act.exportpbit = async () => { const d = await P.askDescription(); if (d === null) return false; return NATV() ? P.saveAsNative(["pbit"], d) : P.saveTyped("pbit", null, d); };
  act.exportpbip = () => (NATV() ? P.saveAsNative(["pbip"]) : P.saveTyped("pbip", null));
})();
