"use strict";
/* Proteger el archivo .binam con contraseña. La contraseña solo viaja al servidor local en el cuerpo de la petición
   y no se guarda en ninguna parte: ni almacenamiento del navegador, ni URL, ni registros. El cifrado lo hace Rust. */
(() => {
  const MIN = 12;
  // sin caracteres que se confunden (0/O, 1/l/I); 20 de 55 posibles ≈ 115 bits
  const ALFABETO = "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  const protegido = () => !!S.model?.protegido;

  const generar = () => {
    let s = "";
    const tope = 256 - (256 % ALFABETO.length);
    while (s.length < 20) for (const b of crypto.getRandomValues(new Uint8Array(32))) if (b < tope && s.length < 20) s += ALFABETO[b % ALFABETO.length];
    return s;
  };

  // diálogo propio (<dialog>): no cierra las demás ventanas y los atajos del programa no actúan debajo
  function dialogo(titulo, cuerpo, botones) {
    return new Promise((resolve) => {
      const dlg = h("dialog", { class: "bd-dlg prot-dlg", "aria-label": titulo });
      let valor = null;
      const cerrar = (v) => { valor = v; dlg.close(); };
      dlg.append(h("form", { onsubmit: (e) => { e.preventDefault(); botones[0].accion(cerrar); } },
        h("div", { class: "bd-body" }, h("span", { class: "bd-ico", "aria-hidden": "true" }, ico("lockfile", 22)),
          h("div", { class: "bd-main" }, h("h3", {}, titulo), ...cuerpo)),
        h("div", { class: "bd-foot" }, ...botones.map((b, i) => h("button", { type: i ? "button" : "submit", id: b.id, class: b.clase || (i ? "bd-no" : "bd-si primary"), onclick: i ? () => b.accion(cerrar) : null }, b.texto)),
          h("button", { type: "button", id: "prot-cancelar", class: "bd-no", onclick: () => dlg.close() }, tr("Cancelar")))));
      dlg.addEventListener("keydown", (e) => e.stopPropagation());
      dlg.addEventListener("close", () => { dlg.querySelectorAll("input").forEach((x) => { x.value = ""; }); dlg.remove(); resolve(valor); }, { once: true });
      document.body.append(dlg);
      dlg.showModal();
      dlg.querySelector("input")?.focus();
    });
  }

  const campo = (id, texto, nueva) => {
    const input = h("input", { id, type: "password", autocomplete: nueva ? "new-password" : "off", spellcheck: false, maxlength: 1024 });
    return { input, fila: h("label", { class: "prot-fila" }, texto, input) };
  };
  const aviso = () => h("p", { class: "prot-error", role: "alert" });

  /* Pide la contraseña hasta que `intentar` la acepta. null = el usuario canceló. */
  async function conContrasena(intentar) {
    let error = "";
    for (;;) {
      const c = campo("prot-clave", tr("Contraseña"));
      const msg = aviso();
      msg.textContent = error;
      const clave = await dialogo(tr("Abrir informe protegido"), [c.fila, msg], [{ id: "prot-abrir", texto: tr("Abrir"), accion: (fin) => { if (c.input.value) fin(c.input.value); else msg.textContent = tr("Escribe la contraseña."); } }]);
      if (clave === null) return null;
      try { return await intentar(clave); } catch (e) {
        if (e.status !== 403 && e.status !== 400) throw e;
        error = e.message;
      }
    }
  }

  async function enviar(cuerpo) {
    const r = await api("POST", "/api/proteccion", JSON.stringify(cuerpo));
    S.model.protegido = r.protegido;
    sync();
    // lo que hay en disco no cambia hasta guardar
    GDX.dirty.on = true;
    toast(r.protegido ? tr("Contraseña puesta. Guarda para cifrar el archivo.") : tr("Contraseña quitada. Guarda para escribir el archivo sin cifrar."));
    await ACT.save();
  }

  ACT.proteger = async () => {
    const antes = protegido();
    const a = campo("prot-nueva", antes ? tr("Contraseña nueva") : tr("Contraseña"), true);
    const b = campo("prot-repetida", tr("Repetir contraseña"), true);
    const msg = aviso();
    const copiar = h("button", { type: "button", id: "prot-copiar", class: "bd-no", onclick: async () => {
      if (!a.input.value) return;
      try { await navigator.clipboard.writeText(a.input.value); msg.textContent = tr("Contraseña copiada."); msg.classList.add("ok"); }
      catch { a.input.type = "text"; a.input.select(); msg.textContent = tr("No se pudo copiar: selecciónala y cópiala."); }
    } }, tr("Copiar"));
    const fuerte = h("button", { type: "button", id: "prot-generar", class: "bd-no", onclick: () => {
      a.input.type = b.input.type = "text";
      a.input.value = b.input.value = generar();
      msg.textContent = "";
    } }, tr("Generar una fuerte"));
    const poner = (fin) => {
      msg.classList.remove("ok");
      if ([...a.input.value].length < MIN) msg.textContent = tr("La contraseña debe tener al menos 12 caracteres.");
      else if (a.input.value !== b.input.value) msg.textContent = tr("Las dos contraseñas no coinciden.");
      else fin({ contrasena: a.input.value });
    };
    const botones = [{ id: "prot-poner", texto: antes ? tr("Cambiar contraseña") : tr("Proteger"), accion: poner }];
    if (antes) botones.push({ id: "prot-quitar", texto: tr("Quitar protección"), clase: "bd-no", accion: (fin) => fin({ quitar: true }) });
    const cuerpo = await dialogo(antes ? tr("Cambiar o quitar contraseña") : tr("Proteger con contraseña"), [
      h("p", {}, tr("El archivo .binam se guarda con cifrado de 256 bits, resistente a la computación cuántica.")),
      a.fila, b.fila, h("div", { class: "prot-botones" }, fuerte, copiar),
      h("p", { class: "prot-aviso" }, tr("Guarda la contraseña en un lugar seguro. Si la pierdes, no se puede recuperar.")),
      msg,
    ], botones);
    if (!cuerpo) return;
    if (cuerpo.quitar && !await DLG.confirm(tr("El archivo se guardará sin cifrar y cualquiera podrá abrirlo. ¿Quitar la contraseña?"), { ok: "Quitar protección", danger: true })) return;
    try { await enviar(cuerpo); } catch (e) { toast(e.message, true); }
  };

  const etiqueta = () => (protegido() ? "Cambiar o quitar\ncontraseña" : "Proteger con\ncontraseña");
  function sync() {
    document.querySelectorAll('.rbtn[data-act="proteger"]').forEach((boton) => {
      const lineas = tr(etiqueta()).split("\n");
      boton.querySelector(".lb").replaceChildren(...lineas.flatMap((t, k) => (k ? [h("br"), " ", t] : [t])));
      boton.title = lineas.join(" ");
      boton.setAttribute("aria-label", boton.title);
    });
    let el = $("#st-prot");
    if (!el) { el = h("span", { id: "st-prot" }, ico("lockfile", 14), " " + tr("Protegido con contraseña")); $("#st-left").after(el); }
    el.hidden = !protegido();
  }

  window.PROT = {
    protegido, sync, etiqueta, conContrasena,
    /* antes de escribir algo que no va cifrado */
    exportar: async () => !protegido() || DLG.confirm(tr("Este informe está protegido con contraseña: lo que exportes saldrá sin cifrar. ¿Exportar?"), { ok: "Exportar sin cifrar" }),
  };
  document.addEventListener("DOMContentLoaded", () => {
    const rc = window.renderCanvas;
    window.renderCanvas = function () { sync(); return rc.apply(this, arguments); };
  });
})();
