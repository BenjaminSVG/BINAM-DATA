/* Programar actualización (función propia de Binam Data: Desktop no la tiene) y franja de estado. */
(() => {
  const ruta = "/api/actualizar";
  const pedir = (accion, extra) => api("POST", ruta, { accion, ...extra });
  const fecha = (s) => (s ? new Date(s * 1000).toLocaleString(I18N.lang === "en" ? "en-US" : "es-ES") : "—");
  const NOMBRE = { sql: "SQL Server", web: tr("Web u OData"), odbc: "ODBC", archivo: tr("Archivo") };
  const situacion = (f) => f.falta ? engineMessage(f.falta) : f.credencial ? tr("Lista (con contraseña guardada)") : f.tipo === "sql" || f.tipo === "odbc" ? tr("Lista (sesión de Windows)") : tr("Conexión lista");

  // ODBC: usuario y contraseña van al Administrador de credenciales de Windows; la página no los vuelve a ver
  function pedirOdbc(cadena, hecho) {
    const user = h("input", { id: "act-odbc-user", type: "text", autocomplete: "off" }), pass = h("input", { id: "act-odbc-pass", type: "password", autocomplete: "off" });
    const msg = h("p", { role: "status" });
    const d = h("dialog", { id: "act-odbc", "aria-label": tr("Contraseña ODBC") }, h("h2", {}, tr("Usuario y contraseña de ODBC")),
      h("p", { class: "muted" }, tr("Se guardan en el Administrador de credenciales de Windows, no en el informe.")), h("p", {}, cadena),
      h("label", { class: "op-row" }, tr("Usuario "), user), h("label", { class: "op-row" }, tr("Contraseña "), pass), msg,
      h("div", { class: "md-f" }, h("button", { type: "button", onclick: () => d.remove() }, tr("Cancelar")),
        h("button", { type: "button", class: "primary", id: "act-odbc-ok", onclick: async () => {
          try {
            await api("POST", "/api/odbc/credentials", { cs: cadena, uid: user.value, pwd: pass.value, recordar: true });
            d.remove(); hecho();
          } catch (e) { msg.textContent = e.message; }
        } }, tr("Guardar"))));
    d.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); d.remove(); } });
    document.body.append(d);
    d.showModal();
    user.focus();
  }

  async function abrir() {
    document.getElementById("act-dialog")?.remove();
    const cerrar = () => dialog.remove();
    const msg = h("p", { id: "act-msg", role: "status" });
    const decir = (t, mal) => { msg.textContent = t; msg.style.color = mal ? "light-dark(#a4262c, var(--error-ink))" : ""; };
    const archivo = h("input", { id: "act-ruta", type: "text", size: 52, value: S.file || "", placeholder: tr("C:\\…\\informe.binam") });
    const tipo = h("select", { id: "act-tipo" }, [["diario", tr("Todos los días")], ["laborables", tr("Días laborables")], ["horas", tr("Cada varias horas")]].map(([v, t]) => h("option", { value: v }, t)));
    const hora = h("input", { id: "act-hora", type: "time", value: "07:00" });
    const cada = h("input", { id: "act-cada", type: "number", min: 1, max: 23, value: 4, style: "width:4em" });
    const cadaFila = h("label", { class: "op-row", hidden: true }, tr("Cada (horas) "), cada);
    tipo.onchange = () => { cadaFila.hidden = tipo.value !== "horas"; };
    const copias = h("input", { id: "act-copias", type: "text", size: 40, placeholder: tr("En tu perfil de usuario") });
    const fuentes = h("div", { id: "act-fuentes" });
    const vacias = h("details", {}, h("summary", {}, tr("Tablas que pueden quedar vacías")), h("div", { id: "act-vacias" }));
    const estado = h("p", { id: "act-estado", class: "muted" });
    const registro = h("ul", { id: "act-registro" });
    let actual = null;
    let revision = 0;
    let consulta = 0;
    let pruebaEnCurso = false;
    const pedido = () => ({
      ruta: archivo.value,
      aprobados: (actual?.fuentes || []).map((f) => f.valor),
      internos: [...fuentes.querySelectorAll("input[data-interno]:checked")].map((i) => i.dataset.interno),
      credencialesWeb: [...fuentes.querySelectorAll("input[data-web]:checked")].map((i) => [i.dataset.web, "/"]),
      permitirVacias: [...dialog.querySelectorAll("#act-vacias input:checked")].map((i) => i.value),
      copias: copias.value.trim(),
      horario: { tipo: tipo.value, hora: hora.value, cada: Number(cada.value) },
    });
    const boton = (id, texto, fn) => h("button", { type: "button", id, onclick: async (e) => {
      const b = e.currentTarget;
      b.disabled = true;
      if (b === probar) pruebaEnCurso = true;
      try { await fn(); } catch (error) { decir(error.message, true); }
      if (b === probar) pruebaEnCurso = false;
      b.disabled = false;
      activar();
    } }, texto);
    const probar = boton("act-probar", tr("Probar ahora"), async () => {
      const inicio = revision;
      probado = false;
      activar();
      decir(tr("Probando, sin escribir el archivo…"));
      const r = await pedir("probar", pedido());
      if (inicio !== revision) {
        if (msg.textContent === tr("Probando, sin escribir el archivo…")) decir("");
        return;
      }
      probado = r.codigo === 0;
      decir(engineMessage(r.mensaje), !probado);
    });
    const guardar = boton("act-guardar", tr("Guardar"), async () => { pintar(await pedir("guardar", pedido())); decir(tr("Actualización programada.")); });
    guardar.classList.add("primary");
    const ahora = boton("act-ahora", tr("Actualizar ahora"), async () => {
      decir(tr("Actualizando…"));
      const r = await pedir("ahora", { ruta: archivo.value });
      await cargar();
      decir(engineMessage(r.mensaje) + (r.codigo === 0 ? tr(" Vuelve a abrir el informe para ver los datos nuevos.") : ""), r.codigo !== 0);
    });
    const pausa = boton("act-pausar", tr("Pausar"), async () => pintar(await pedir(actual.autorizacion.pausada ? "reanudar" : "pausar", { ruta: archivo.value })));
    const quitar = boton("act-quitar", tr("Quitar"), async () => { pintar(await pedir("quitar", { ruta: archivo.value })); decir(tr("Programación quitada.")); });
    const ver = boton("act-ver", tr("Ver registro"), async () => {
      const r = await pedir("registro", { ruta: archivo.value });
      registro.replaceChildren(...(r.lineas.length ? r.lineas.map((l) => h("li", {}, `${fecha(l.fin)} · ${engineMessage(l.mensaje)}`)) : [h("li", {}, tr("Todavía no hay actualizaciones."))]));
    });
    let probado = false;
    function activar() {
      const hay = !!actual?.autorizacion;
      probar.disabled = pruebaEnCurso || !actual || !!actual.motivo;
      guardar.disabled = !probado;
      ahora.hidden = pausa.hidden = quitar.hidden = ver.hidden = !hay;
      pausa.textContent = actual?.autorizacion?.pausada ? tr("Reanudar") : tr("Pausar");
    }
    function pintar(e) {
      actual = e;
      const a = e.autorizacion;
      fuentes.replaceChildren(h("p", {}, tr("De dónde salen los datos")), e.motivo ? h("p", { id: "act-motivo" }, engineMessage(e.motivo)) : h("ul", {}, e.fuentes.map((f) => h("li", {},
        `${NOMBRE[f.tipo]}: ${f.valor.replace(/^tds:\/\//, "")} · ${situacion(f)} `,
        !f.red ? null : h("label", {}, h("input", { type: "checkbox", "data-interno": f.valor, checked: a?.internos?.includes(f.valor) || f.valor.includes("(localdb)") }), tr(" Red interna")),
        f.tipo === "web" && f.credencial ? h("label", {}, h("input", { type: "checkbox", "data-web": f.valor, checked: (a?.credencialesWeb || []).some((g) => g[0] === f.valor) }), tr(" Usar la credencial guardada")) : null,
        f.tipo === "odbc" && !f.falta ? h("button", { type: "button", "data-odbc": f.valor, onclick: () => pedirOdbc(f.valor, cargar) }, tr("Poner contraseña")) : null,
        f.tipo === "sql" && window.pedirCredencialSql ? h("button", { type: "button", onclick: () => window.pedirCredencialSql(f.valor).catch((x) => decir(x.message, true)) }, tr("Poner contraseña")) : null))),
        !e.motivo && !e.fuentes.length ? h("p", { class: "muted" }, tr("Sin orígenes externos.")) : null);
      dialog.querySelector("#act-vacias").replaceChildren(...e.tablas.map((t) => h("label", { class: "op-row" }, h("input", { type: "checkbox", value: t, checked: a?.permitirVacias?.includes(t) }), " " + t)));
      if (a) {
        tipo.value = a.horario?.tipo || "diario"; hora.value = a.horario?.hora || "07:00"; cada.value = a.horario?.cada || 4; copias.value = a.copias || ""; tipo.onchange();
        estado.textContent = (a.pausada ? tr("En pausa. ") : "") + tr("Próxima: {0}. Última: {1}.", a.pausada ? "—" : e.proxima || "—", e.ultimo ? `${fecha(e.ultimo.fin)} · ${engineMessage(e.ultimo.mensaje)}` : tr("todavía ninguna"));
      } else estado.textContent = tr("Este informe no está programado.");
      activar();
    }
    async function cargar() {
      const turno = ++consulta;
      revision++;
      probado = false;
      activar();
      try {
        const e = await pedir("estado", { ruta: archivo.value });
        if (turno === consulta) { pintar(e); decir(""); }
      } catch (error) {
        if (turno === consulta) { actual = null; fuentes.replaceChildren(); activar(); decir(error.message, true); }
      }
    }
    archivo.onchange = cargar;
    const dialog = h("dialog", { id: "act-dialog", "aria-label": tr("Programar actualización") },
      h("h2", {}, tr("Programar actualización")),
      h("p", { class: "muted" }, tr("Windows actualiza el informe sin abrir Binam Data. El equipo debe estar encendido y con tu sesión iniciada. Si algo falla, el archivo queda como estaba. Función propia de Binam Data.")),
      h("label", { class: "op-row" }, tr("Informe "), archivo),
      h("label", { class: "op-row" }, tr("Cuándo "), tipo, tr(" a las "), hora), cadaFila,
      fuentes, vacias,
      h("label", { class: "op-row" }, tr("Carpeta de las 3 últimas copias "), copias),
      estado, msg, registro,
      h("div", { class: "md-f" }, probar, guardar, ahora, pausa, quitar, ver, h("span", { class: "sp" }), h("button", { type: "button", id: "act-cerrar", onclick: cerrar }, tr("Cerrar"))));
    dialog.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); cerrar(); } });
    dialog.addEventListener("input", (e) => {
      revision++;
      probado = false;
      if (e.target === archivo) {
        consulta++;
        actual = null;
        fuentes.replaceChildren();
        dialog.querySelector("#act-vacias").replaceChildren();
        estado.textContent = registro.textContent = "";
        decir("");
      }
      activar();
    });
    document.body.append(dialog);
    dialog.showModal();
    activar();
    if (archivo.value) await cargar();
    else decir(tr("Guarda primero el informe como .binam o escribe su ruta."));
  }
  window.programarActualizacion = abrir;

  /* franja al abrir un informe programado que falló o no se actualiza */
  window.franjaActualizacion = async (file) => {
    document.getElementById("act-franja")?.remove();
    if (!/\.(?:binam|openbi)(\.json)?$/i.test(file || "")) return;
    let e;
    try { e = await pedir("estado", { ruta: file }); } catch { return; }
    const sh = document.querySelector(".shell");
    if (!e.aviso || !sh) return;
    sh.before(h("div", { id: "act-franja", class: "loadband", role: "status" }, h("span", { class: "msg" }, e.aviso),
      h("button", { class: "link", onclick: abrir }, tr("Ver actualización programada"))));
  };
})();
