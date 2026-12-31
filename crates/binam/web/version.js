"use strict";

const VERSION = (() => {
  const estado = () => api("GET", "/api/version/estado");
  const enviar = (accion, datos = {}) => api("POST", "/api/version/" + accion, datos);
  const boton = (texto, onclick, primary = false) => h("button", { onclick, class: primary ? "primary" : "" }, texto);
  const espera = () => new Promise((resolve) => setTimeout(resolve, 300));
  const ocupado = () => !!document.querySelector(".mdl-modal,.pq-back,#aviso-privacidad") ||
    (typeof FB !== "undefined" && !!FB.cur) ||
    document.activeElement?.matches("textarea,input:not([type=checkbox]),[contenteditable=true]");
  const formulaPendiente = () => {
    const formula = $("#pq-formula");
    return !!formula && formula.dataset.orig !== undefined && formula.value !== formula.dataset.orig;
  };
  const HORA = 60 * 60 * 1000;
  const modos = [
    ["desactivadas", tr("Desactivadas")],
    ["avisar", tr("Avisar")],
    ["automaticas", tr("Automáticas")],
  ];
  const pregunta = tr("¿Buscar versiones nuevas en GitHub?");
  const privacidad = tr("Solo se consulta si hay una versión nueva. Tus informes y datos no salen de tu equipo.");
  const habilitado = (actual) => actual.permiso === true && actual.modo !== "desactivadas" && !actual.sinRed;
  let iniciada = false;
  let instalando = false;
  let busqueda;
  let descarga;
  let proxima;
  let reintento = 0;

  async function resultado(fase, avance = () => {}) {
    let actual = await estado();
    while (actual.fase === fase) {
      avance(actual);
      await espera();
      actual = await estado();
    }
    return actual;
  }

  function tarjeta(titulo, texto, ...elementos) {
    let panel = $("#aviso-version");
    if (!panel) {
      panel = h("section", { id: "aviso-version", "aria-label": tr("Actualizaciones") });
      document.body.append(panel);
    }
    panel.replaceChildren(h("div", { role: "status" }, h("strong", {}, titulo), h("p", {}, texto)),
      h("div", { class: "version-acciones" }, ...elementos));
  }

  function enlace(actual) {
    return h("a", { href: actual.descargas, target: "_blank", rel: "noopener" }, tr("Descarga manual"));
  }

  function errorEnTarjeta(actual, error, intentar) {
    tarjeta(tr("No se pudo completar la actualización"), I18N.lang === "en" && error ? engineMessage(error) : error, boton(tr("Reintentar"), intentar, true), enlace(actual));
  }

  async function instalar(actual) {
    if (instalando || busqueda) return;
    if (ocupado() || formulaPendiente()) {
      toast(tr("Termina o cancela la edición."), true);
      return;
    }
    instalando = true;
    tarjeta(tr("Preparando el reinicio"), tr("Guardando una copia de recuperación…"));
    try {
      await enviar("instalar", await prepararRecuperacion());
      // la copia nueva ya contiene lo recuperado antes; la vieja se ofrecería después como trabajo pendiente
      await borrarCopiaRecuperada().catch(() => {});
      window.ipc.postMessage(JSON.stringify({ op: "closeConfirmed" }));
    } catch (error) {
      errorEnTarjeta(actual, error.message, () => instalar(actual));
      instalando = false;
    }
  }

  function presentar(actual) {
    const disponible = actual.disponible;
    if (instalando) return;
    if (!habilitado(actual) || !disponible || disponible.version === actual.omitida) {
      $("#aviso-version")?.remove();
      return;
    }
    const cerrar = boton("×", async () => {
      cerrar.disabled = true;
      try {
        await enviar("omitir", { version: disponible.version });
        presentar(await estado());
      } catch (error) {
        cerrar.disabled = false;
        toast(error.message, true);
      }
    });
    cerrar.setAttribute("aria-label", tr("Cerrar aviso de actualización"));
    cerrar.className = "version-cerrar";
    const notas = h("a", { href: actual.descargas.replace(/latest$/, "tag/v" + disponible.version),
      target: "_blank", rel: "noopener" }, tr("Notas de la versión"));
    if (actual.fase === "listo") {
      const reiniciar = boton(tr("Reiniciar para actualizar"), () => instalar(actual), true);
      reiniciar.addEventListener("mousedown", (event) => event.preventDefault());
      tarjeta(tr("Versión {0} descargada", disponible.version),
        tr("Tu trabajo no se perderá: se guarda una copia y se recupera al volver."), notas, reiniciar, cerrar);
      return;
    }
    if (actual.fase === "descargando") {
      const porcentaje = actual.porcentaje ?? 0;
      const progreso = $("#version-progreso");
      if (progreso) {
        progreso.value = porcentaje;
        $("#version-porcentaje").textContent = porcentaje + " %";
      } else {
        tarjeta(tr("Descargando"),
          h("span", { id: "version-porcentaje" }, porcentaje + " %"),
          h("progress", { id: "version-progreso", max: 100, value: porcentaje, "aria-label": tr("Descargando") }));
      }
      return;
    }
    if (actual.fase === "error") {
      errorEnTarjeta(actual, actual.error, () => descargar(actual));
      return;
    }
    const accion = actual.automatica ? boton(I18N.lang === "en" ? "Update" : "Actualizar", () => descargar(actual), true) : enlace(actual);
    tarjeta(tr("Actualización disponible"), tr("Binam Data v{0} está lista.", disponible.version),
      h("span", { class: "version-nota" }, tr("Tu trabajo no se perderá durante la actualización.")), notas, accion, cerrar);
  }

  function descargar(actual) {
    if (descarga || busqueda || instalando) return;
    descarga = (async () => {
      try {
        await enviar("descargar");
        presentar(await resultado("descargando", presentar));
      } catch (error) {
        const nuevo = await estado().catch(() => actual);
        if (habilitado(nuevo)) errorEnTarjeta(nuevo, error.message, () => descargar(nuevo));
      }
    })().finally(() => { descarga = null; });
  }

  function programar(actual, fallo) {
    clearTimeout(proxima);
    if (!NAT() || !habilitado(actual)) return;
    reintento = fallo ? Math.min(reintento ? reintento * 2 : 1, 6) : 0;
    proxima = setTimeout(() => buscar(), (reintento || 24) * HORA);
  }

  function buscar(manual = false) {
    if (instalando) return Promise.resolve({});
    if (busqueda) return busqueda;
    clearTimeout(proxima);
    busqueda = (async () => {
      let actual;
      let error;
      try {
        await descarga;
        actual = await estado();
        if (!habilitado(actual) || instalando) return { actual };
        await enviar("buscar", { manual });
        actual = await resultado("buscando");
        error = actual.errorBusqueda;
      } catch (fallo) {
        error = fallo.message;
        actual = await estado().catch(() => actual);
      }
      return { actual, error };
    })().then(({ actual, error }) => {
      busqueda = null;
      // Si falla también la consulta local, la siguiente vuelta revalida el permiso antes de buscar.
      programar(actual ?? { permiso: true }, !!error);
      if (actual && habilitado(actual) && !instalando) {
        if (error && manual) errorEnTarjeta(actual, error, () => buscar(true));
        if (!error) {
          presentar(actual);
          if (actual.modo === "automaticas" && actual.automatica && actual.fase === "disponible" &&
              actual.disponible && actual.disponible.version !== actual.omitida) descargar(actual);
        }
      }
      return { actual, error };
    });
    return busqueda;
  }

  function dialogoPermiso(responder, opciones) {
    // ACT.notice cierra los diálogos existentes al abrirse.
    opciones?.remove();
    const modal = ACT.notice(pregunta, privacidad);
    modal.id = "permiso-version";
    if (opciones) {
      opciones.inert = true;
      modal.before(opciones);
      const resolver = responder;
      const cerrar = (check) => {
        modal.remove();
        opciones.inert = false;
        resolver(check);
      };
      modal.querySelector(".md-x").onclick = () => cerrar(false);
      modal.addEventListener("keydown", (e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        cerrar(false);
      });
      responder = cerrar;
    }
    modal.querySelector(".md-f").replaceChildren(
      boton(tr("No buscar"), () => responder(false)), boton(tr("Permitir búsqueda"), () => responder(true), true),
    );
    return modal;
  }

  async function preguntar() {
    while (ocupado() || formulaPendiente()) await espera();
    const actual = await estado();
    if (actual.permiso !== null || actual.modo === "desactivadas" || actual.sinRed) return;
    const modal = dialogoPermiso(async (check) => {
      const botones = modal.querySelectorAll("button");
      botones.forEach((boton) => { boton.disabled = true; });
      try {
        await enviar("permiso", { check });
        modal.remove();
        if (check) await buscar();
      } catch (error) {
        botones.forEach((boton) => { boton.disabled = false; });
        toast(error.message, true);
      }
    });
  }

  async function iniciar() {
    if (iniciada || !NAT() || $("#aviso-privacidad")) return;
    iniciada = true;
    try {
      const vuelta = NAT().recuperacion;
      if (vuelta?.id) {
        while (ocupado() || formulaPendiente()) await espera();
        const texto = vuelta.fallo
          ? tr("La actualización falló (código {0}). La copia de recuperación sigue disponible.", vuelta.fallo)
          : tr("Se reinició Binam Data. Si usabas el conector MCP, reinicia la aplicación de IA.");
        ACT.notice(vuelta.fallo ? tr("Actualización fallida") : tr("Actualización terminada"), texto,
          tr("Para usar la red de los informes, vuelve a activarla y aprueba sus orígenes."));
      }
      const actual = await estado();
      if (actual.sinRed || actual.modo === "desactivadas") return;
      if (actual.permiso === null) await preguntar();
      else if (actual.permiso) await buscar();
    } catch { programar({ permiso: true }, true); }
  }

  async function opciones(panel) {
    const contenido = h("div");
    const mensaje = h("p", { role: "status" });
    panel.append(contenido, mensaje);
    const mostrar = (texto) => { mensaje.textContent = texto; };
    const dibujar = (actual) => {
      const selector = h("select", { "aria-label": tr("Modo de actualización") },
        modos.map(([value, texto]) => h("option", { value }, texto)));
      selector.value = actual.modo ?? "avisar";
      const buscarAhora = boton(tr("Buscar actualizaciones"), async () => {
        buscarAhora.disabled = selector.disabled = true;
        mostrar(tr("Buscando…"));
        try {
          const { actual: nuevo, error } = await buscar(true);
          if (nuevo) {
            dibujar(nuevo);
            if (error && habilitado(nuevo)) errorEnTarjeta(nuevo, error, () => buscar(true));
            if (!error && nuevo.fase === "actual") mostrar(tr("Tienes la última versión."));
            else if (error || nuevo.disponible) {
              panel.closest(".mdl-modal")?.remove();
            }
          } else {
            mostrar(error || "");
          }
        } finally {
          buscarAhora.disabled = selector.disabled = false;
        }
      });
      buscarAhora.disabled = !habilitado(actual);
      selector.addEventListener("change", async () => {
        const modo = selector.value;
        selector.disabled = buscarAhora.disabled = true;
        try {
          if (modo !== "desactivadas" && actual.permiso !== true) {
            if (actual.sinRed || !await new Promise((resolver) => {
              dialogoPermiso(resolver, panel.closest(".mdl-modal"));
            })) return;
            await enviar("permiso", { check: true, modo });
          } else {
            await enviar("modo", { modo });
          }
          const nuevo = await estado();
          dibujar(nuevo);
          if (!habilitado(nuevo)) {
            programar(nuevo, false);
            presentar(nuevo);
          } else if (!habilitado(actual) || modo === "automaticas") {
            await buscar();
          }
        } catch (error) {
          mostrar(error.message);
        } finally {
          selector.value = actual.modo ?? "avisar";
          selector.disabled = false;
          buscarAhora.disabled = !habilitado(actual);
          if (selector.isConnected) selector.focus();
        }
      });
      contenido.replaceChildren(h("label", {}, tr("Modo de actualización "), selector), buscarAhora);
      mostrar(actual.sinRed ? tr("La red está desactivada.") : "");
    };
    try { dibujar(await estado()); }
    catch (error) { mostrar(error.message); }
  }

  document.addEventListener("DOMContentLoaded", iniciar);
  document.addEventListener("binam:privacy", iniciar);
  return { opciones };
})();
