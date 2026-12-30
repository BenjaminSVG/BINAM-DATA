"use strict";

/* Confirmación central de la ejecución de scripts (Python.Execute / R.Execute), contrato de notes/45:
   POST /api/m/run responde 403 {code:"script_confirmation_required", error} si la evaluación alcanza un script habilitado y la petición no lleva confirm_run:true;
   POST /api/m/steps devuelve {status:"not_evaluated"} (neutro) para esos pasos. Este envoltorio de window.api pregunta UNA vez por sesión del navegador
   (solo en memoria, nunca en localStorage), reintenta la misma petición con confirm_run:true y la añade a las siguientes peticiones de vista previa, carga y actualización.
   No activa nunca la política de scripting (eso solo se hace en Opciones con confirm_script_exec). Cualquier otro 403 se propaga igual que hoy.
   Único nombre global: ScriptConfirm { ensure(explicit), confirmed() } (explicit: acción del usuario, ignora el enfriamiento). */
(() => {
  const CODE = "script_confirmation_required";
  const CANCELLED = tr("Ejecución de scripts cancelada");
  const COOLDOWN_MS = 4000;
  const FALLBACK = tr("Ejecutará código arbitrario con tus permisos. El script puede acceder a tus archivos y a la red, sin sandbox de red.");
  const api0 = window.api;
  let confirmed = false, pending = null, coolUntil = 0;

  const cancelledError = () => { const e = new Error(CANCELLED); e.code = "script_cancelled"; return e; };
  const wantsFlag = (method, url) => method === "POST" && /^\/api\/(m\/(run|steps)|queries(\/refresh)?|refresh)(\?|$)/.test(String(url));

  function withFlag(body) {
    if (body == null) return { confirm_run: true };
    if (typeof body === "string") { try { const o = JSON.parse(body); if (o && typeof o === "object" && !Array.isArray(o)) return { ...o, confirm_run: true }; } catch { /* no es JSON */ } return body; }
    return body && typeof body === "object" && !Array.isArray(body) ? { ...body, confirm_run: true } : body;
  }

  async function warningText() {
    try { const s = await api0("GET", "/api/scripting/settings"); if (s && typeof s.warning === "string" && s.warning) return s.warning; } catch { /* sin ajustes: texto por defecto */ }
    return FALLBACK;
  }

  function dialog(warning) {
    return new Promise((resolve) => {
      let done = false;
      const finish = (v) => { if (done) return; done = true; if (dlg.open) dlg.close(); dlg.remove(); resolve(v); };
      const no = h("button", { type: "button", id: "sc-cancel", onclick: () => finish(false) }, tr("Cancelar"));
      const yes = h("button", { type: "button", class: "primary", id: "sc-confirm", onclick: () => finish(true) }, "Confirmar");
      const p = h("p", { id: "sc-warn", class: "md-err" }); p.textContent = warning;
      const dlg = h("dialog", { id: "script-confirm", "aria-label": tr("Ejecutar scripts") }, h("h2", {}, tr("Ejecutar scripts")), p,
        h("p", {}, tr("El script solo se envía al motor local de Binam Data. ¿Quieres ejecutarlo?")), h("div", { class: "md-f" }, no, yes));
      dlg.addEventListener("cancel", (e) => { e.preventDefault(); e.stopPropagation(); finish(false); }); // Escape cancela
      dlg.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); finish(false); } });
      document.body.append(dlg);
      dlg.showModal();
      no.focus();
    });
  }

  /* Pregunta si hace falta (una sola vez aunque haya varias peticiones a la vez); true si hay confirmación. */
  async function ensure(explicit) {
    if (confirmed) return true;
    if (!explicit && Date.now() < coolUntil) return false;
    if (!pending) pending = (async () => {
      try {
        const ok = await dialog(await warningText());
        if (ok) confirmed = true; else coolUntil = Date.now() + COOLDOWN_MS;
        return ok;
      } finally { pending = null; }
    })();
    return pending;
  }

  window.api = async function (method, url, body) {
    const flagged = wantsFlag(method, url);
    const send = (b) => api0.call(this, method, url, b);
    try {
      return await send(flagged && confirmed ? withFlag(body) : body);
    } catch (error) {
      if (!flagged || !error || error.status !== 403 || error.code !== CODE) throw error;
      if (!(await ensure())) throw cancelledError();
      return send(withFlag(body));
    }
  };

  window.ScriptConfirm = { ensure, confirmed: () => confirmed };
})();
