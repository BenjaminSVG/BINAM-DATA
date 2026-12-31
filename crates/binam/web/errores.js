"use strict";
/* Informe de errores asistido (docs/PLAN-ERRORES.md). Se carga pronto para anotar también los fallos del arranque.
   Solo salen de aquí el tipo y las ubicaciones «script:línea»; el mensaje del error nunca. */
(() => {
  const enviados = new Set();
  const api = async (ruta, datos) => {
    const r = await fetch("/api/errores" + ruta, datos === undefined ? {} : { method: "POST", body: JSON.stringify(datos) });
    const j = await r.json();
    if (!r.ok) throw new Error(j.error || "error");
    return j;
  };

  // ubicaciones propias de una pila de V8, sin el mensaje (que puede llevar datos)
  function sitios(error, archivo, linea) {
    const base = location.origin + "/";
    let pila = String(error?.stack || "");
    if (error?.message) pila = pila.split(String(error.message)).join("");
    const salida = [];
    for (const renglon of pila.split("\n")) {
      const m = /^\s*at .*?(https?:\/\/[^\s()]+?\.js):(\d+)/.exec(renglon);
      if (m && m[1].startsWith(base)) salida.push(m[1].slice(base.length) + ":" + m[2]);
    }
    if (!salida.length && archivo?.startsWith(base) && linea) salida.push(archivo.slice(base.length) + ":" + linea);
    return salida.slice(0, 8);
  }

  function anotar(tipo, ubicaciones) {
    const clave = tipo + ubicaciones.join();
    if (enviados.size >= 20 || enviados.has(clave)) return;
    enviados.add(clave);
    api("/js", { tipo, ubicaciones }).catch(() => {});
  }
  // «ResizeObserver loop…» lo lanza el navegador cuando un reajuste queda para el siguiente fotograma: no es un error y no trae archivo ni línea
  window.addEventListener("error", (e) => { if (!/^ResizeObserver loop/.test(e.message)) anotar("js-error", sitios(e.error, e.filename, e.lineno)); });
  window.addEventListener("unhandledrejection", (e) => { if (!e.reason?.obsoleta) anotar("js-promesa", sitios(e.reason)); });

  function informar(cierre) {
    const idioma = window.I18N?.lang === "en" ? "en" : "es";
    const caja = h("textarea", { class: "err-desc", rows: 4, maxlength: 1500, "aria-label": tr("Descripción (opcional)"), placeholder: tr("¿Qué estabas haciendo? (opcional)") });
    const vista = h("pre", { class: "err-texto", tabindex: 0, "aria-label": tr("Texto del informe") });
    const estado = h("p", { class: "muted", role: "status" });
    const copiar = h("button", {}, tr("Copiar"));
    const abrir = h("button", { class: "primary" }, tr("Abrir en GitHub"));
    const borrar = h("button", {}, tr("Borrar registro"));
    const cerrar = h("button", {}, tr("Cerrar"));
    let turno = 0, espera = 0, texto = "";

    async function actualizar() {
      const mio = ++turno;
      abrir.disabled = copiar.disabled = true;
      try {
        const r = await api("/informe", { descripcion: caja.value, idioma });
        if (mio !== turno) return;
        texto = r.texto;
        vista.textContent = texto; // nunca HTML: el registro es texto no fiable
        abrir.disabled = copiar.disabled = false;
      } catch (e) { if (mio === turno) estado.textContent = e.message; }
    }
    caja.addEventListener("input", () => { turno++; abrir.disabled = copiar.disabled = true; clearTimeout(espera); espera = setTimeout(actualizar, 200); });
    copiar.addEventListener("click", async () => {
      try { await navigator.clipboard.writeText(texto); estado.textContent = tr("Copiado al portapapeles."); }
      catch { estado.textContent = tr("No se pudo copiar. Selecciona el texto y cópialo."); }
    });
    // el enlace no lleva el informe: se copia aquí y el usuario lo pega en GitHub
    abrir.addEventListener("click", async () => {
      abrir.disabled = true;
      let copiado = true;
      try { await navigator.clipboard.writeText(texto); } catch { copiado = false; }
      try {
        await api("/abrir", { idioma });
        estado.textContent = copiado
          ? tr("Informe copiado y GitHub abierto. Pégalo con Ctrl+V; nada se publica hasta que lo confirmes allí.")
          : tr("GitHub abierto. Selecciona el texto de arriba, cópialo y pégalo allí.");
      } catch (e) { estado.textContent = tr(e.message); }
      abrir.disabled = false;
    });
    borrar.addEventListener("click", async () => {
      try { await api("/borrar", {}); enviados.clear(); estado.textContent = tr("Registro borrado."); }
      catch (e) { estado.textContent = e.message; }
      await actualizar();
    });

    const m = ACT.dlg(tr("Informar de un error"), [
      cierre ? h("p", {}, h("b", {}, tr("Binam Data se cerró de forma inesperada la última vez."))) : null,
      h("p", {}, tr("Nada se envía solo. Este es el texto completo que se publicaría en GitHub, donde cualquiera puede verlo. No incluye datos, nombres, rutas ni mensajes de error; revisa lo que escribas tú.")),
      caja, vista, estado,
    ], [borrar, h("span", { class: "sp" }), copiar, abrir, cerrar], "err-box");
    cerrar.addEventListener("click", () => m.remove());
    actualizar();
  }

  document.addEventListener("DOMContentLoaded", () => { ACT.errorReport = () => informar(false); });
  // tras un cierre inesperado se ofrece el informe una vez
  document.addEventListener("binam:startup-settled", async () => {
    try {
      if ((await api("")).cierre) { await api("/visto", {}); informar(true); }
    } catch { /* sin servidor no hay nada que ofrecer */ }
  });
})();
