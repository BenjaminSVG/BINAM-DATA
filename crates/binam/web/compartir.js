"use strict";
/* Informes compartidos con una carpeta que ya se sincroniza (docs/PLAN-COLABORAR.md, apartado 2). Apagado hasta que se pulsa un botón.
   Lo que llega de otra persona no es de fiar: se pinta siempre como texto y el servidor lo abre pidiendo confirmación. */
(() => {
  const AVISO = "Quien tenga acceso a la carpeta verá los datos de las tablas, incluidas las columnas sensibles. Las contraseñas y las rutas se quitan de las consultas, pero un secreto escrito en un parámetro cualquiera no se detecta.";

  // diálogo que responde con el valor del botón pulsado (null: Cancelar, Escape o ✕)
  const preguntar = (titulo, cuerpo, botones, clase, sinCancelar) => new Promise((res) => {
    const m = ACT.dlg(titulo, cuerpo, [], clase);
    let hecho = false;
    const fin = (v) => { if (hecho) return; hecho = true; mo.disconnect(); m.remove(); res(v); };
    const mo = new MutationObserver(() => { if (!m.isConnected) fin(null); });
    mo.observe(document.body, { childList: true });
    m.querySelector(".md-f").append(h("span", { class: "sp" }), ...botones.map((b) =>
      h("button", { id: b.id, class: b.primario ? "primary" : "", onclick: () => { const v = b.valor ? b.valor() : true; if (v !== undefined) fin(v); } }, tr(b.texto))),
    ...(sinCancelar ? [] : [h("button", { id: "comp-cancelar", onclick: () => fin(null) }, tr("Cancelar"))]));
  });
  const carpeta = () => new Promise((res) => window.pickFolder("", res, () => res(null)));
  // cada orden nombra el informe que esta ventana tiene delante (S.serial) y, si ya hay carpeta, la que se mostró
  const post = (accion, cuerpo = {}) => api("POST", "/api/compartir/" + accion, { serial: S.serial, ...cuerpo });
  function pedirContrasena(crear) {
    const campo = h("input", { id: "comp-contrasena", type: "password", autocomplete: crear ? "new-password" : "off", class: "gdf-in" });
    const aviso = h("p", { role: "status" });
    return preguntar(crear ? "Proteger con contraseña" : "Abrir carpeta protegida", [
      h("label", { class: "gdf-row" }, tr("Contraseña"), campo),
      crear ? h("button", { id: "comp-generar", onclick: () => {
        campo.type = "text";
        campo.value = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
        campo.focus();
        campo.select();
      } }, tr("Generar contraseña")) : null,
      crear ? h("p", {}, tr("Guarda la contraseña en un lugar seguro. Si la pierdes, no se puede recuperar.")) : null,
      aviso,
    ], [{ id: "comp-desbloquear", texto: "Continuar", primario: true, valor: () => {
      if (crear && [...campo.value].length < 12) {
        aviso.textContent = tr("La contraseña debe tener al menos 12 caracteres.");
        return undefined;
      }
      if (!campo.value) {
        aviso.textContent = tr("Escribe la contraseña de la carpeta compartida.");
        return undefined;
      }
      const valor = campo.value;
      campo.value = "";
      return valor;
    } }]).finally(() => { campo.value = ""; });
  }

  async function conContrasena(accion, cuerpo) {
    const r = await post(accion, cuerpo);
    if (r.estado !== "contrasena") return r;
    const contrasena = await pedirContrasena(false);
    return contrasena === null ? null : post(accion, { ...cuerpo, contrasena });
  }

  async function estado() {
    const e = await api("GET", "/api/compartir");
    if (!e.por_confirmar) return e;
    const si = await preguntar("Compartir", [
      h("p", {}, tr("Este informe dice estar compartido en la carpeta que se muestra. Úsala solo si es el informe que compartiste ahí.")),
      h("p", { id: "comp-destino" }, h("code", {}, e.por_confirmar)),
    ], [{ id: "comp-usar", texto: "Usar esta carpeta", primario: true }]);
    if (!si) return null;
    await post("confirmar", { destino: e.por_confirmar });
    return api("GET", "/api/compartir");
  }
  // una carpeta de otro equipo se confirma antes de tocarla
  async function enRed(orden) {
    let r = await orden({});
    if (r.estado !== "remota") return r;
    const si = await preguntar("Compartir", [
      h("p", {}, tr("La carpeta está en otro equipo: {0}. Al abrirla, Windows puede presentarle tu usuario. Continúa solo si conoces ese equipo.", r.destino)),
    ], [{ id: "comp-red", texto: "Continuar", primario: true }]);
    return si ? orden({ red_confirmada: r.destino }) : null;
  }

  // lo escrito en la ventana tiene que estar en el servidor antes de publicar o fusionar
  async function volcar() {
    if (PQ.dirty) throw new Error(tr("Aplica o descarta primero los cambios pendientes de las consultas."));
    if (typeof DAXV !== "undefined") await DAXV.flush();
    await api("PUT", "/api/report?serial=" + S.serial, JSON.stringify(S.report, REPORT_REPLACER));
  }
  async function recargar(pagina) {
    window.TRUST?.banner(null);
    PQ.dirty = false;
    S.sel = S.cross = null;
    await loadAll();
    if (S.report.pages[pagina]) { S.page = pagina; renderAll(); }
    window.PEND?.sync();
  }
  const conAvisos = (f) => async () => {
    try { await f(); } catch (e) { toast(e.message, true); }
  };

  const SECCION = { tables: "Tabla", measures: "Medida", relationships: "Relación", queries: "Consulta", calcs: "Cálculo", calc_groups: "Grupo de cálculo", pages: "Página", visuals: "Objeto visual", bookmarks: "Marcador", cols: "Columna", storage: "Almacenamiento", params: "Parámetro", hierarchies: "Jerarquía", roles: "Rol" };
  function nombre(clave) {
    const partes = [];
    let seccion = null;
    for (const c of clave) {
      if (c === "#orden") partes.push(tr("orden"));
      else if (c === "report" || c === "meta") seccion = null;
      else if (seccion) {
        let id = c;
        try { id = JSON.parse(c).join(" → "); } catch { /* clave de un mapa */ }
        partes.push(tr(SECCION[seccion]) + " «" + id + "»");
        seccion = null;
      } else if (SECCION[c]) seccion = c;
      else partes.push(c);
    }
    if (seccion) partes.push(tr(SECCION[seccion]));
    return partes.join(" · ") || tr("Ajustes generales del informe");
  }

  // mío o suyo, objeto a objeto; devuelve las elecciones o null
  function elegir(conflictos) {
    const elegido = new Map();
    const radio = (i, lado, texto) => h("label", {}, h("input", { type: "radio", name: "comp-" + i, value: lado, onchange: () => elegido.set(i, lado) }), " " + tr(texto));
    const version = (texto, v) => h("div", { class: "comp-ver" }, h("b", {}, tr(texto)), h("code", {}, v ?? tr("(borrado)")));
    const filas = conflictos.map((c, i) => h("fieldset", { class: "comp-conflicto" }, h("legend", {}, nombre(c.clave)),
      h("div", { class: "comp-lados" }, radio(i, "mio", "Mío"), radio(i, "suyo", "Suyo")), version("Mío", c.mio), version("Suyo", c.suyo)));
    const todos = (lado) => filas.forEach((f) => { const r = f.querySelector(`input[value="${lado}"]`); r.checked = true; r.dispatchEvent(new Event("change")); });
    const aviso = h("p", { class: "muted", role: "status" });
    return preguntar("Cambios en el mismo objeto", [
      h("p", {}, tr("Estos objetos cambiaron en tu informe y en la carpeta. Elige cuál queda en cada uno; lo demás se une solo.")),
      h("div", { class: "gdf-pr" }, h("button", { id: "comp-todo-mio", onclick: () => todos("mio") }, tr("Todo mío")), h("button", { id: "comp-todo-suyo", onclick: () => todos("suyo") }, tr("Todo suyo"))),
      ...filas, aviso,
    ], [{
      id: "comp-resolver", texto: "Aceptar", primario: true,
      valor: () => {
        if (elegido.size < conflictos.length) { aviso.textContent = tr("Falta elegir en {0} objetos.", conflictos.length - elegido.size); return undefined; }
        return conflictos.map((c, i) => ({ clave: c.clave, lado: elegido.get(i) }));
      },
    }], "wide");
  }

  // repite la operación mientras queden objetos por elegir
  async function conEleccion(accion, cuerpo) {
    let elecciones = [];
    for (;;) {
      const r = await conContrasena(accion, { ...cuerpo, elecciones });
      if (!r) return null;
      if (r.estado !== "conflictos") return r;
      const nuevas = await elegir(r.conflictos);
      if (!nuevas) return null;
      elecciones = elecciones.concat(nuevas);
    }
  }
  const faltan = (n) => (n ? " " + tr("Aún faltan cosas por sincronizar en la carpeta.") : "");

  // el servidor nombra cada campo con su ruta interna («queries[Ventas].m: …»): se cuenta en llano
  function explicar(q) {
    let m;
    if ((m = /^queries\[(.*)\]\.m: /.exec(q))) return tr("Consulta «{0}»: contraseñas y rutas de tu equipo. Quien la reciba tendrá que volver a indicarlas para actualizar los datos.", m[1]);
    if ((m = /^meta\.storage\.(.*)\.partitions\.source: /.exec(q))) return tr("Tabla «{0}»: contraseñas y rutas de tu equipo de su origen de datos.", m[1]);
    if (q.startsWith("report.pages.visuals.action: ")) return tr("Las contraseñas escritas dentro de los enlaces de botones e imágenes.");
    if (q.endsWith(": ruta del perfil de usuario")) return tr("El nombre de tu carpeta de usuario de Windows.");
    return null; // «load» es el estado de la última actualización: interno, no hace falta contarlo
  }

  // el menú de la cinta y el del botón verde de arriba; este añade las exportaciones, que también sirven para pasar el informe
  function menuCompartir(ancla, extra = []) {
    document.querySelectorAll(".mdl-menu").forEach((x) => x.remove());
    const r = ancla.getBoundingClientRect();
    const item = (texto, icono, accion) => h("button", { class: "mi-ic", role: "menuitem", "data-comp": accion, onclick: () => { mn.remove(); ACT[accion](); } }, ico(icono, 16), h("span", {}, tr(texto)));
    const mn = h("div", { class: "mdl-menu", role: "menu", "data-menu": "compartido", style: `right:${Math.max(4, innerWidth - r.right - 160)}px;top:${r.bottom + 2}px` },
      item("Compartir", "share", "compartir"), item("Publicar mis cambios", "publish", "publicarCambios"), item("Traer cambios", "refresh", "traerCambios"), item("Historial", "recent", "historialCompartido"),
      h("hr", {}), item("Abrir informe compartido", "people", "abrirCompartido"),
      extra.length ? h("hr", {}) : null, ...extra.map((x) => item(...x)));
    document.body.append(mn);
    setTimeout(() => document.addEventListener("click", () => mn.remove(), { once: true }), 0);
  }
  ACT.menuCompartido = () => menuCompartir(document.querySelector('.rbtn[data-act="menuCompartido"]'));
  ACT.sharemenu = () => menuCompartir(document.getElementById("btn-share"), [["Exportar a PDF", "report", "pdf"], ["Exportar a PowerPoint", "report", "pptx"]]);

  ACT.compartir = conAvisos(async () => {
    const ya = await api("GET", "/api/compartir");
    const proteger = h("input", { id: "comp-proteger", type: "checkbox" });
    const aviso = h("b", {}, tr(AVISO));
    proteger.addEventListener("change", () => {
      aviso.textContent = tr(proteger.checked ? "Quien tenga la contraseña podrá ver los datos compartidos, incluidas las columnas sensibles." : AVISO);
    });
    const si = await preguntar("Compartir", [
      h("p", {}, tr("Elige una carpeta que ya se sincroniza (OneDrive, Google Drive, Dropbox o una red local). La otra persona abre el informe desde esa misma carpeta.")),
      h("p", { id: "comp-aviso" }, aviso),
      h("label", {}, proteger, " " + tr("Proteger con contraseña")),
      ya.vinculado ? h("p", { class: "muted" }, tr("Carpeta actual: {0}", ya.carpeta)) : null,
    ], [{ id: "comp-elegir", texto: "Elegir carpeta…", primario: true }]);
    const ruta = si && await carpeta();
    if (!ruta) return;
    const serial = S.serial;
    const contrasena = proteger.checked ? await pedirContrasena(true) : null;
    if (proteger.checked && contrasena === null) return;
    const r = await enRed((red) => conContrasena("vincular", {
      serial, carpeta: ruta, aceptado: true, ...red,
      ...(proteger.checked ? { proteger: true, contrasena } : {}),
    }));
    if (!r) return;
    GDX.dirty.on = true;
    if (!r.versiones) await ACT.publicarCambios();
    else toast(tr("Informe compartido en {0}", r.carpeta));
  });

  ACT.publicarCambios = conAvisos(async () => {
    const e = await estado();
    if (!e) return;
    if (!e.vinculado) return ACT.compartir();
    const serial = S.serial;
    const autor = h("input", { id: "comp-autor", class: "gdf-in", value: e.autor || window.localProfile?.() || "", maxlength: 80 });
    const comentario = h("textarea", { id: "comp-comentario", class: "gdx-text", maxlength: 2000 });
    const falta = h("p", { class: "muted", role: "status" });
    const datos = await preguntar("Publicar mis cambios", [
      h("p", { class: "muted" }, tr("Carpeta actual: {0}", e.carpeta)),
      h("p", { class: "muted" }, tr("Revisa qué datos sensibles contiene el informe antes de publicar.")),
      h("label", { class: "gdf-row" }, tr("Tu nombre"), autor),
      h("label", { class: "gdf-row" }, tr("Comentario"), comentario), falta,
    ], [{
      id: "comp-publicar", texto: "Publicar", primario: true,
      valor: () => {
        if (autor.value.trim()) return { autor: autor.value, comentario: comentario.value };
        falta.textContent = tr("Escribe tu nombre para publicar.");
        autor.focus();
        return undefined;
      },
    }]);
    if (!datos) return;
    await volcar();
    const r = await conContrasena("publicar", { ...datos, serial, destino: e.carpeta });
    if (!r) return;
    if (r.estado === "hay_cambios") {
      if (await preguntar("Publicar mis cambios", [h("p", {}, tr("Otra persona publicó cambios que no tienes. Tráelos antes de publicar."))], [{ id: "comp-traer", texto: "Traer cambios", primario: true }])) await ACT.traerCambios();
      return;
    }
    GDX.dirty.on = true;
    const resultado = r.nueva ? tr("Cambios publicados") : tr("No había cambios que publicar");
    toast(resultado);
    const quitado = [...new Set(r.quitado.map(explicar).filter(Boolean))];
    if (quitado.length) await preguntar(resultado, [
      h("p", { id: "comp-publicado" }, h("b", {}, r.nueva ? tr("Tus cambios ya están en la carpeta compartida.") : tr("La carpeta compartida ya estaba al día."))),
      h("p", {}, tr("Por seguridad, la copia compartida no lleva estos datos (en tu equipo siguen igual):")),
      h("ul", { id: "comp-quitado" }, quitado.map((q) => h("li", {}, q))),
    ], [{ texto: "Aceptar", primario: true }], "", true);
  });

  ACT.traerCambios = conAvisos(async () => {
    const e = await estado();
    if (!e) return;
    if (!e.vinculado) return ACT.compartir();
    await volcar();
    const pagina = S.page;
    const r = await conEleccion("traer", { serial: S.serial, destino: e.carpeta });
    if (!r) return;
    GDX.dirty.on = true;
    if (r.cambiado) await recargar(pagina);
    toast((r.cambiado ? tr("Cambios traídos") : tr("No hay cambios nuevos")) + faltan(r.pendientes));
  });

  ACT.historialCompartido = conAvisos(async () => {
    const e = await estado();
    if (!e) return;
    if (!e.vinculado) return ACT.compartir();
    const serial = S.serial;
    const r = await conContrasena("historial", { serial, destino: e.carpeta });
    if (!r) return;
    let id = null;
    const filas = r.versiones.map((v) => h("tr", {},
      h("td", {}, new Date(v.cuando * 1000).toLocaleString(I18N.lang)), h("td", {}, v.autor), h("td", { class: "comp-com" }, v.comentario),
      h("td", {}, h("button", { class: "comp-recuperar", disabled: !v.completa, title: v.completa ? tr("Recuperar esta versión") : tr("Aún se está sincronizando"), onclick: (ev) => { id = v.id; ev.target.closest(".mdl-modal").querySelector("#comp-hecho").click(); } }, tr("Recuperar")))));
    const si = await preguntar("Historial", [
      r.versiones.length ? h("table", { id: "comp-historial", class: "comp-tabla" }, h("tr", {}, h("th", {}, tr("Fecha")), h("th", {}, tr("Autor")), h("th", {}, tr("Comentario")), h("th", {})), filas) : h("p", {}, tr("Todavía no hay versiones publicadas.")),
      r.pendientes ? h("p", { class: "muted" }, faltan(r.pendientes)) : null,
    ], [{ id: "comp-hecho", texto: "Aceptar", primario: true }], "wide", true);
    if (!si || !id || !(await confirmReplace())) return;
    await volcar();
    const pagina = S.page;
    if (!(await conContrasena("recuperar", { id, serial, destino: e.carpeta }))) return;
    GDX.dirty.on = true;
    await recargar(pagina);
    toast(tr("Versión recuperada. Publica para que los demás la reciban."));
  });

  ACT.abrirCompartido = conAvisos(async () => {
    if (!(await confirmReplace())) return;
    const ruta = await carpeta();
    if (!ruta) return;
    const serial = S.serial;
    const r = await enRed((red) => conEleccion("abrir", { serial, carpeta: ruta, ...red }));
    if (!r) return;
    S.page = 0;
    S.file = S.confirmOverwrite = null;
    await recargar(0);
    GDX.dirty.on = true;
    window.START?.done();
    toast(tr("Informe compartido abierto") + faltan(r.pendientes));
  });
})();
