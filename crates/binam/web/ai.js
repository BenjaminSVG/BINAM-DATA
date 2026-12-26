"use strict";

/* Asistente IA (fase A de docs/AI.md): ajustes en Opciones y panel de chat.
   Contrato: /api/ai/{settings,key,test,chat}. La clave solo viaja por PUT /api/ai/key y no se conserva en el cliente.
   Todo texto del proveedor se pinta con textContent / nodos de texto, nunca como HTML. */
(() => {
  const CAT = "Asistente IA";
  const route = "/api/ai";
  let settings = null;
  const history = []; // {role, content}; solo en memoria
  let abort = null;

  async function load() {
    settings = await api("GET", route + "/settings");
    return settings;
  }

  // La tabla de categorías de Opciones es privada de chrome.js: se añade el botón al panel izquierdo
  // cada vez que Opciones lo redibuja y se rellena el panel derecho a mano.
  function addCategory() {
    const left = $(".opbox .op-l");
    if (!left || $("#ai-cat", left)) return;
    const anchor = $(".op-c[data-c='Uso y datos de diagnóstico']", left);
    const btn = h("button", {
      id: "ai-cat", class: "op-c", "data-c": CAT, onclick: () => {
        left.querySelectorAll(".op-c.on").forEach((b) => b.classList.remove("on"));
        btn.classList.add("on");
        $(".opbox .op-r").replaceChildren(h("h2", {}, CAT));
        drawSettings();
      },
    }, CAT);
    if (anchor) anchor.after(btn); else left.append(btn);
  }

  function drawSettings() {
    const pane = $(".opbox .op-r");
    if (!pane || !$(`.opbox .op-c.on[data-c='${CAT}']`) || $("#ai-settings", pane)) return;
    const section = h("section", { id: "ai-settings" }, "Cargando…");
    pane.append(section);
    load().then(() => build(section), (e) => { section.textContent = "Asistente IA no disponible: " + e.message; });
  }

  function build(section) {
    const s = settings, p = s.profile || {};
    const msg = h("p", { id: "ai-msg", role: "status", class: "muted" });
    const say = (t, bad) => { msg.textContent = t; msg.style.color = bad ? "light-dark(#a4262c, var(--error-ink))" : ""; };
    const enabled = h("input", { type: "checkbox", id: "ai-enabled", checked: !!s.enabled });
    const name = h("input", { type: "text", id: "ai-name", value: p.name || "" });
    const url = h("input", { type: "text", id: "ai-url", value: p.base_url || "", size: 36, placeholder: "https://… o http://localhost:11434" });
    const model = h("input", { type: "text", id: "ai-model", value: p.model || "" });
    const level = h("select", { id: "ai-level" },
      h("option", { value: "schema" }, "Solo esquema"), h("option", { value: "aggregates" }, "Agregados (herramientas)"));
    level.value = s.data_level === "aggregates" ? "aggregates" : "schema";
    const maxRows = h("input", { type: "number", id: "ai-maxrows", min: 1, max: 200, step: 1, value: s.max_rows || 50 });
    let confirmed = false; // el usuario aceptó el cuadro de «Agregados» al editar
    const warn = h("p", { id: "ai-warn", class: "muted" });
    const showWarn = () => {
      warn.textContent = level.value === "aggregates"
        ? "Nivel Agregados: además del esquema y tu mensaje, el modelo puede ejecutar consultas DAX de solo lectura (run_dax). Al proveedor se envían hasta max_rows filas por resultado de DAX (nunca tablas completas) y los nombres de las herramientas que llame. Las columnas marcadas como sensibles se excluyen."
        : "Al preguntar se envía al proveedor el esquema del modelo (tablas, columnas, tipos, medidas y relaciones) y tu mensaje. Nunca se envían filas de datos.";
      maxRows.disabled = level.value !== "aggregates";
    };
    level.addEventListener("change", () => {
      if (level.value === "aggregates" && settings.data_level !== "aggregates") {
        confirmed = false;
        askAggregates(() => { confirmed = true; showWarn(); }, () => { level.value = "schema"; showWarn(); });
      }
      showWarn();
    });
    showWarn();
    const key = h("input", { type: "password", id: "ai-key", autocomplete: "off", spellcheck: "false", placeholder: s.has_key ? "Clave guardada (no se muestra)" : "Clave de API" });
    const keyState = h("span", { id: "ai-keystate", class: "muted" }, s.has_key ? "Clave guardada en el almacén de credenciales." : "Sin clave.");
    const row = (label, el) => h("label", { class: "op-row" }, label, el);
    const guard = async (f) => { try { await f(); } catch (e) { say(e.message, true); } };
    const refreshKey = () => {
      keyState.textContent = settings.has_key ? "Clave guardada en el almacén de credenciales." : "Sin clave.";
      key.placeholder = settings.has_key ? "Clave guardada (no se muestra)" : "Clave de API";
    };
    const profile = () => ({ name: name.value.trim(), base_url: url.value.trim(), model: model.value.trim() });
    const save = () => guard(async () => {
      const body = { enabled: enabled.checked, profile: profile(), data_level: level.value };
      if (level.value === "aggregates") {
        const n = Number(maxRows.value);
        if (!Number.isInteger(n) || n < 1 || n > 200) throw new Error("max_rows debe ser un entero entre 1 y 200.");
        body.max_rows = n;
        if (confirmed) body.confirm_data_level = true;
      }
      settings = await api("PUT", route + "/settings", body);
      confirmed = false;
      say("Ajustes guardados.");
      sync();
    });
    section.replaceChildren(
      optionSwitch("Activar el Asistente IA", enabled),
      row("Nombre del perfil", name), row("URL base", url), row("Modelo", model),
      row("Nivel de datos", level), row("Filas máximas por resultado (1 a 200)", maxRows),
      warn,
      h("p", { id: "ai-net", class: "muted" },
        "Si la URL no es local (localhost / 127.0.0.1) hace falta activar «Permitir conexiones de red» en Configuración > Seguridad."),
      row("Clave de API", key),
      h("div", { class: "op-row" },
        h("button", { type: "button", id: "ai-keysave", onclick: () => guard(async () => {
          const v = key.value;
          if (!v) throw new Error("Escribe una clave.");
          await api("PUT", route + "/key", { key: v });
          key.value = ""; // la clave no se queda en el DOM
          await load(); refreshKey(); say("Clave guardada.");
        }) }, "Guardar clave"),
        h("button", { type: "button", id: "ai-keydel", onclick: () => guard(async () => {
          await api("DELETE", route + "/key"); key.value = ""; await load(); refreshKey(); say("Clave eliminada.");
        }) }, "Quitar clave"), keyState),
      h("div", { class: "op-row" },
        h("button", { type: "button", id: "ai-save", class: "primary", onclick: save }, "Guardar ajustes"),
        h("button", { type: "button", id: "ai-test", onclick: () => guard(async () => {
          say("Probando…");
          const r = await api("POST", route + "/test");
          say((r.ok ? "Conexión correcta" : "Error de conexión") + (r.message ? ": " + r.message : "") + (r.latency_ms != null ? ` (${r.latency_ms} ms)` : ""), !r.ok);
        }) }, "Probar conexión")),
      h("div", { class: "op-row" }, contextBox("ai-ctx")),
      msg,
      h("h3", { style: "margin:14px 0 2px" }, "Tu propia IA (MCP)"), mcpSwitch(),
      h("p", { class: "muted" }, "Lo que lea (esquema y resultados) llega a esa IA y a su proveedor. Sus cambios se aplican al momento y se deshacen con Ctrl+Z."));
  }

  function askAggregates(ok, cancel) {
    const no = h("button", { type: "button", id: "ai-agg-no", onclick: () => { cancel(); dialog.close(); } }, "Cancelar");
    const yes = h("button", { type: "button", id: "ai-agg-yes", class: "primary", onclick: () => { ok(); dialog.close(); } }, "Confirmar");
    const dialog = h("dialog", { id: "ai-confirm", "aria-label": "Enviar agregados al proveedor" },
      h("h2", {}, "Enviar agregados al proveedor"),
      h("p", {}, "El modelo podrá ejecutar consultas DAX de solo lectura sobre tus datos. Se enviarán al proveedor hasta max_rows filas por resultado de DAX, nunca tablas completas, y las columnas sensibles se excluyen. ¿Continuar?"),
      h("div", { class: "md-f" }, no, yes));
    dialog.addEventListener("keydown", (e) => { if (e.key === "Escape") e.stopPropagation(); });
    dialog.addEventListener("cancel", () => cancel());
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    no.focus();
  }

  // Panel «Contexto enviado»: lo que GET /api/ai/context dice que viajaría en el prompt de sistema. Todo con textContent.
  function contextBox(id) {
    const info = h("p", { id: id + "-info", class: "muted" });
    const tools = h("p", { id: id + "-tools", class: "muted" });
    const text = h("pre", { id: id + "-text", style: "max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-word;background:light-dark(#f3f2f1, var(--surface-subtle));padding:6px;margin:0" });
    const box = h("div", { id, hidden: true }, info, tools, text);
    const btn = h("button", { type: "button", id: id + "-btn", onclick: async () => {
      try {
        const c = await api("GET", route + "/context?include_schema=true");
        info.textContent = `Contexto enviado: ${c.schema_tables} tablas de esquema, ${c.bytes} bytes. Nivel de datos: ${c.data_level === "aggregates" ? "agregados" : "solo esquema"}, máx. filas por resultado: ${c.max_rows}.`;
        tools.textContent = "Herramientas habilitadas: " + ((c.tools || []).length ? c.tools.join(", ") : "ninguna");
        text.textContent = c.schema_text || "";
      } catch (e) { info.textContent = "Contexto no disponible: " + e.message; tools.textContent = ""; text.textContent = ""; }
      box.hidden = false;
    } }, "Ver contexto enviado");
    return h("div", { style: "display:flex;flex-direction:column;gap:4px;width:100%" }, btn, box);
  }

  /* ---------- panel de chat ---------- */
  const style = h("style", {}, `
    #ai-panel{position:fixed;right:0;top:96px;bottom:24px;width:340px;background:var(--panel);border-left:1px solid light-dark(#c8c6c4, var(--line2));box-shadow:-2px 0 8px rgba(0,0,0,.12);display:flex;flex-direction:column;z-index:15;font-size:13px}
    #ai-panel[hidden]{display:none}
    #ai-panel .ai-h{display:flex;align-items:center;gap:8px;padding:8px 10px;border-bottom:1px solid light-dark(#e1dfdd, var(--line));font-weight:600}
    #ai-panel .ai-h span{flex:1}
    #ai-log{flex:1;overflow:auto;padding:8px 10px;display:flex;flex-direction:column;gap:8px}
    #ai-log .ai-u,#ai-log .ai-a{white-space:pre-wrap;word-break:break-word;padding:6px 8px;border-radius:4px;max-width:92%}
    #ai-log .ai-u{background:light-dark(#e8f1fb, var(--sel));align-self:flex-end}
    #ai-log .ai-a{background:light-dark(#f3f2f1, var(--surface-subtle));align-self:flex-start}
    #ai-log .ai-e{color:light-dark(#a4262c, var(--error-ink))}
    #ai-log details.ai-t{font-size:12px;color:light-dark(#323130, var(--ink));background:light-dark(#faf9f8, var(--surface-subtle));border:1px solid light-dark(#e1dfdd, var(--line));border-radius:4px;padding:2px 6px;align-self:flex-start;max-width:92%;word-break:break-word}
    #ai-log details.ai-t.ai-tbad summary{color:light-dark(#a4262c, var(--error-ink))}
    #ai-log details.ai-t pre{margin:2px 0;white-space:pre-wrap}
    #ai-sent{padding:2px 10px;font-size:11px;color:var(--muted);min-height:14px}
    #ai-panel .ai-f{display:flex;flex-direction:column;gap:6px;padding:8px 10px;border-top:1px solid light-dark(#e1dfdd, var(--line))}
    #ai-panel textarea{resize:none;height:56px;font:inherit}
    #ai-panel .ai-b{display:flex;gap:6px;align-items:center}
    #ai-log .ai-prop{border:1px solid light-dark(#e1dfdd, var(--line));border-radius:6px;padding:8px;background:var(--panel);align-self:stretch;max-width:100%;display:flex;flex-direction:column;gap:6px}
    #ai-log .ai-prop .ai-prop-s{font-weight:600}
    #ai-log .ai-prop .ai-prop-v{font-size:12px;color:light-dark(#323130, var(--ink));display:flex;flex-direction:column;gap:3px}
    #ai-log .ai-prop .ai-prop-v pre{margin:0;white-space:pre-wrap;word-break:break-word;background:light-dark(#faf9f8, var(--surface-subtle));border:1px solid light-dark(#e1dfdd, var(--line));border-radius:4px;padding:4px;font-size:11px}
    #ai-log .ai-prop .ai-thumb{height:132px;overflow:hidden;border:1px solid light-dark(#edebe9, var(--line));border-radius:4px;background:var(--panel)}
    #ai-log .ai-prop .ai-prop-b{display:flex;gap:6px;align-items:center}
    #ai-log .ai-prop .ai-prop-t{font-size:11px;color:var(--muted)}
    #ai-log .ai-prop .ai-e{color:light-dark(#a4262c, var(--error-ink))}
  `);
  document.head.append(style);

  const log = h("div", { id: "ai-log", role: "log", "aria-live": "polite" });
  const sent = h("div", { id: "ai-sent", role: "status" });
  const input = h("textarea", { id: "ai-input", "aria-label": "Mensaje para el Asistente IA", placeholder: "Pregunta sobre el modelo…" });
  const schema = h("input", { type: "checkbox", id: "ai-schema", checked: true });
  const sendBtn = h("button", { type: "button", id: "ai-send", class: "primary", onclick: () => send() }, "Enviar");
  const cancelBtn = h("button", { type: "button", id: "ai-cancel", hidden: true, onclick: () => abort && abort.abort() }, "Cancelar");
  const panel = h("aside", { id: "ai-panel", hidden: true, "aria-label": CAT },
    h("div", { class: "ai-h" }, h("span", {}, CAT),
      h("button", { type: "button", id: "ai-clear", onclick: () => { history.length = 0; log.replaceChildren(); sent.textContent = ""; } }, "Nueva conversación"),
      h("button", { type: "button", id: "ai-close", "aria-label": "Cerrar", onclick: () => { panel.hidden = true; } }, "×")),
    log, sent, h("div", { style: "padding:0 10px" }, contextBox("ai-ctx2")),
    h("div", { class: "ai-f" }, input,
      h("div", { class: "ai-b" }, h("label", {}, schema, " Incluir esquema"), h("span", { class: "st-sp", style: "flex:1" }), cancelBtn, sendBtn)));
  document.body.append(panel);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } });

  const shortcut = h("button", { id: "ai-open", type: "button", onclick: () => toggle() }, CAT);
  $(".statusbar").insertBefore(shortcut, $(".statusbar .st-sp"));

  function sync() {
    const on = settings && settings.enabled;
    shortcut.hidden = !on;
    if (!on) panel.hidden = true;
  }
  async function toggle() {
    if (!panel.hidden) { panel.hidden = true; return; }
    try { await load(); } catch (e) { toast(e.message, true); return; }
    sync();
    if (!settings.enabled) { toast("Activa el Asistente IA en Opciones.", true); ACT.options(); setTimeout(() => $("#ai-cat")?.click(), 0); return; }
    panel.hidden = false; input.focus();
  }
  ACT.assistant = toggle;

  function addMsg(cls, text) {
    const d = h("div", { class: cls });
    d.textContent = text;
    log.append(d); log.scrollTop = log.scrollHeight;
    return d;
  }

  function explain(status, detail) {
    if (status === 401) return "El proveedor rechazó la clave (401). Revísala en Opciones > Asistente IA.";
    if (status === 403) return /red/i.test(detail || "") ? "Red no permitida (403). Activa «Permitir conexiones de red» en Configuración > Seguridad o usa una URL local." : "Acceso denegado (403)" + (detail ? ": " + detail : "");
    if (status === 429) return "Demasiadas peticiones (429). Espera un momento e inténtalo de nuevo.";
    return detail || "Error " + status;
  }

  async function send() {
    const text = input.value.trim();
    if (!text || abort) return;
    input.value = ""; sent.textContent = "";
    history.push({ role: "user", content: text });
    addMsg("ai-u", text);
    let out = addMsg("ai-a", "");
    const outs = [out], calls = new Map();
    const ctl = abort = new AbortController();
    sendBtn.disabled = true; cancelBtn.hidden = false;
    let acc = "", failed = null;
    try {
      const r = await fetch(route + "/chat", {
        method: "POST", signal: ctl.signal,
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ messages: history, include_schema: schema.checked }),
      });
      if (!r.ok) {
        const j = await r.json().catch(() => ({}));
        throw Object.assign(new Error(explain(r.status, j.error)), { shown: true });
      }
      const reader = r.body.getReader(), dec = new TextDecoder();
      let buf = "";
      const handle = (line) => {
        if (!line.startsWith("data:")) return;
        let ev; try { ev = JSON.parse(line.slice(5).trim()); } catch { return; }
        if (typeof ev.delta === "string") {
          if (!out) { out = addMsg("ai-a", ""); outs.push(out); }
          out.dataset.t = (out.dataset.t || "") + ev.delta; acc += ev.delta; out.textContent = out.dataset.t; log.scrollTop = log.scrollHeight;
        }
        if (ev.tool_call && typeof ev.tool_call === "object") {
          const tc = ev.tool_call, name = String(tc.name), sum = h("summary", {});
          sum.textContent = "Ejecutando " + name + "…";
          const det = h("details", { class: "ai-t" }, sum);
          const pre = h("pre", {}); pre.textContent = "args: " + JSON.stringify(tc.args == null ? {} : tc.args);
          det.append(pre);
          log.append(det); log.scrollTop = log.scrollHeight;
          calls.set(String(tc.id), { name, det, sum, pre });
          out = null; // el texto posterior va en un mensaje nuevo, tras la línea de la herramienta
        }
        if (ev.tool_result && typeof ev.tool_result === "object") {
          const tr = ev.tool_result, c = calls.get(String(tr.id));
          if (c) {
            const bad = tr.ok === false || !!tr.error;
            c.sum.textContent = bad ? `Error en ${c.name}: ${tr.error == null ? "error" : String(tr.error)}`
              : `Ejecutó ${c.name}: ${tr.rows == null ? 0 : tr.rows} filas, truncado: ${tr.truncated ? "sí" : "no"}`;
            c.det.classList.toggle("ai-tbad", bad);
            if (Array.isArray(tr.columns)) c.pre.textContent += "\ncolumnas: " + tr.columns.map(String).join(", ");
          }
        }
        if (ev.proposal && typeof ev.proposal === "object") showProposal(ev.proposal);
        if (ev.error) failed = String(ev.error);
        if (ev.done && ev.sent) {
          const n = Number(ev.sent.tool_calls) || 0;
          sent.textContent = n > 0
            ? `Enviado: ${ev.sent.schema_tables} tablas de esquema, ${ev.sent.bytes} bytes, ${n} llamadas a herramientas, ${Number(ev.sent.rows_sent) || 0} filas enviadas al proveedor.`
            : `Enviado: ${ev.sent.schema_tables} tablas de esquema, ${ev.sent.bytes} bytes (sin filas).`;
        }
      };
      for (;;) {
        const { value, done } = await reader.read();
        buf += dec.decode(value || new Uint8Array(), { stream: !done });
        let i;
        while ((i = buf.indexOf("\n")) >= 0) { handle(buf.slice(0, i).replace(/\r$/, "")); buf = buf.slice(i + 1); }
        if (done) { if (buf) handle(buf); break; }
      }
    } catch (e) {
      failed = e.name === "AbortError" ? null : e.message;
      if (e.name === "AbortError") sent.textContent = "Cancelado.";
    } finally {
      abort = null; sendBtn.disabled = false; cancelBtn.hidden = true;
    }
    if (acc) history.push({ role: "assistant", content: acc });
    for (const o of outs) if (!o.textContent) o.remove();
    if (failed) {
      const e = addMsg("ai-a ai-e", failed); e.setAttribute("role", "alert");
    }
  }

  /* ---------- fase C: propuestas con vista previa, Aplicar/Descartar y deshacer ----------
     El servidor solo propone; aquí se valida el payload contra el modelo abierto y solo el botón
     «Aplicar» crea el visual/página/medida reutilizando las funciones de edición de siempre
     (addVisual, addPage, place_field, POST /api/measures), en una sola entrada de deshacer. */
  const PROP_KIND = { visual: "Visual", page: "Página", measure: "Medida", column: "Columna", relationship: "Relación" };
  const WELL_ALIAS = { category: "groups", legend: "series", latitude: "lat", longitude: "lon" };
  const stripRep = () => JSON.stringify(S.report, (k, x) => (k[0] === "_" ? undefined : x));
  // identidad del estado sobre el que se puede deshacer: informe y definiciones del modelo
  const stamp = () => stripRep() + JSON.stringify([(S.model?.measures || []).map((m) => [m.name, m.expression]), (S.model?.relationships || []).map((r) => [r.from, r.to, r.active]), (S.model?.tables || []).map((t) => [t.name, t.columns.map((c) => c.name)])]);
  const aiUndo = [], aiRedo = []; // medidas propuestas: el deshacer de informe (M5) solo cubre S.report
  const cloneJ = (x) => JSON.parse(JSON.stringify(x));

  const findTable = (n) => {
    const s = String(n || "");
    return (S.model?.tables || []).find((t) => t.name === s) || (S.model?.tables || []).find((t) => t.name.toLowerCase() === s.toLowerCase()) || null;
  };
  // «Tabla[Columna]» -> columna; nombre suelto -> medida. Lanza si no existe en el modelo.
  function resolveField(ref) {
    const s = String(ref ?? "").trim(), m = /^(.*?)\[(.*)\]$/.exec(s);
    if (m && !m[1].trim()) return resolveField(m[2].trim()); // «[Medida]»
    if (m) {
      const t = findTable(m[1]);
      const c = t && (t.columns.find((x) => x.name === m[2].trim()) || t.columns.find((x) => x.name.toLowerCase() === m[2].trim().toLowerCase()));
      if (!t || !c) throw new Error(`campo desconocido: ${s}`);
      return { kind: "column", table: t.name, column: c.name, type: c.type || "text" };
    }
    const ms = S.model?.measures || [];
    const me = ms.find((x) => x.name === s) || ms.find((x) => x.name.toLowerCase() === s.toLowerCase());
    if (me) return { kind: "measure", name: me.name };
    throw new Error(`campo desconocido: ${s}`);
  }
  // Valida un visual propuesto sin tocar el informe; devuelve el plan a aplicar.
  function planVisual(spec) {
    if (!spec || typeof spec !== "object" || Array.isArray(spec)) throw new Error("visual inválido");
    const type = String(spec.type || "");
    if (!TD[type]) throw new Error(`tipo de visual desconocido: ${type || "(vacío)"}`);
    const fields = spec.fields == null ? {} : spec.fields;
    if (typeof fields !== "object" || Array.isArray(fields)) throw new Error("fields debe ser un objeto");
    const items = [];
    for (const [k0, refs] of Object.entries(fields)) {
      const key = WELL_ALIAS[k0] || k0, w = wellDef(type, key);
      if (!w) throw new Error(`«${TD[type].label}» no admite el campo «${k0}»`);
      for (const r of Array.isArray(refs) ? refs : [refs]) {
        const f = resolveField(r);
        if (w[3] === "col" ? f.kind !== "column" : !isValField(f)) throw new Error(`«${TD[type].label}» no admite ${f.kind === "measure" ? "la medida" : "la columna"} «${f.name || f.column}» en «${w[1]}»`);
        items.push([key, f, w[2]]);
      }
    }
    const pos = spec.position;
    let p = null;
    if (pos != null) {
      if (typeof pos !== "object") throw new Error("posición inválida");
      p = { x: +pos.x, y: +pos.y, w: +pos.w, h: +pos.h };
      if (![p.x, p.y, p.w, p.h].every((n) => isFinite(n))) throw new Error("posición inválida");
    }
    const title = spec.title == null ? "" : String(spec.title).slice(0, 500);
    return { type, title, pos: p, items, text: spec.text == null ? "" : String(spec.text) };
  }
  function planPage(spec) {
    if (!spec || typeof spec !== "object" || Array.isArray(spec)) throw new Error("página inválida");
    const vs = spec.visuals == null ? [] : spec.visuals;
    if (!Array.isArray(vs)) throw new Error("visuals debe ser una lista");
    if (vs.length > 12) throw new Error("máximo 12 visuales por página");
    return { name: spec.name == null ? "" : String(spec.name).slice(0, 200), plans: vs.map(planVisual) };
  }
  function resolvePageIdx(ref) {
    const pages = S.report?.pages || [];
    if (ref == null || ref === "") return S.page ?? 0;
    if (typeof ref === "number" && Number.isInteger(ref)) { if (ref < 0 || ref >= pages.length) throw new Error(`no existe la página ${ref}`); return ref; }
    const s = String(ref).trim(), low = s.toLowerCase();
    let i = pages.findIndex((x) => x.id === s || x.name.toLowerCase() === low);
    if (i < 0 && /^\d+$/.test(s)) i = +s;
    if (i < 0 || i >= pages.length) throw new Error(`no existe la página «${s}»`);
    return i;
  }
  // Visual independiente para la vista previa: no entra en S.report.
  function planToVisual(plan) {
    const v = { id: "_aiprev", type: plan.type, x: 0, y: 0, w: 6, h: 5, fields: {}, format: { title: { text: plan.title || TD[plan.type].label } }, filters: [], interactions: {} };
    if (plan.type === "textbox") v.html = plan.text;
    norm(v);
    for (const [key, f, max] of plan.items) place_field(v, key, f, max);
    return v;
  }
  function applyPlan(v, plan) {
    if (plan.pos) Object.assign(v, { x: plan.pos.x, y: plan.pos.y, w: Math.max(2, plan.pos.w), h: Math.max(2, plan.pos.h) });
    for (const [key, f, max] of plan.items) place_field(v, key, f, max);
    if (plan.title.trim()) setTitle(v, plan.title.trim());
  }
  async function metaEntry(name, value) { // PUT /api/meta sustituye meta entera; null borra la entrada de la medida
    const meta = (S.model.meta ||= {});
    const ms = (meta.measures ||= {});
    if (value == null) delete ms[name]; else ms[name] = value;
    if (!Object.keys(ms).length) delete meta.measures;
    S.model = await api("PUT", "/api/meta", meta);
  }
  function measureEntry(name, home, dax, prevMeta, nextMeta) {
    const snap = stamp();
    return {
      snap,
      async undo() {
        try {
          S.model = await api("DELETE", "/api/measures?name=" + encodeURIComponent(name));
          await metaEntry(name, prevMeta);
          renderAll(); toast(`Medida «${name}» eliminada`);
          return true;
        } catch (e) { toast(e.message, true); return false; }
      },
      async redo() {
        try {
          S.model = await api("POST", "/api/measures", { name, home, expression: dax });
          if (nextMeta) await metaEntry(name, nextMeta);
          renderAll(); toast(`Medida «${name}» restaurada`);
          return true;
        } catch (e) { toast(e.message, true); return false; }
      },
    };
  }
  // Columna o relación: se deshace con la ruta inversa mientras el informe no haya cambiado.
  function modelEntry(label, remove, create) {
    const run = async (f, done) => {
      try { S.model = await f(); renderAll(); toast(`${label} ${done}`); return true; } catch (e) { toast(e.message, true); return false; }
    };
    return { snap: stamp(), undo: () => run(remove, "deshecha"), redo: () => run(create, "restaurada") };
  }
  async function applyProposal(p) {
    if (!S.report || !S.model) throw new Error("el informe no está cargado");
    const pl = p.payload;
    if (p.kind === "visual") {
      const plan = planVisual(pl); // valida todo antes de tocar el informe
      const pi = resolvePageIdx(pl && pl.page);
      const prev = S.page; S.page = pi;
      try { applyPlan(addVisual(plan.type), plan); } finally { S.page = prev; }
      setView("report"); renderAll();
    } else if (p.kind === "page") {
      const plan = planPage(pl); // valida todos los visuales antes de crear la página
      addPage();
      const pg = page();
      if (plan.name) pg.name = plan.name;
      for (const pv of plan.plans) applyPlan(addVisual(pv.type), pv);
      setView("report"); renderAll();
    } else if (p.kind === "measure") {
      if (!pl || typeof pl !== "object") throw new Error("payload de medida inválido");
      const name = String(pl.name || "").trim(), home = String(pl.table || "").trim(), dax = String(pl.dax ?? pl.expression ?? "").trim();
      if (!name) throw new Error("la medida necesita un nombre");
      if (!dax) throw new Error("la medida necesita una expresión DAX");
      const t = findTable(home); if (!t) throw new Error(`no existe la tabla «${home}»`);
      if ((S.model.measures || []).some((m) => m.name.toLowerCase() === name.toLowerCase())) throw new Error(`ya existe la medida «${name}»`);
      const fmt = pl.format_string == null ? null : String(pl.format_string).slice(0, 200);
      const desc = pl.description == null ? null : String(pl.description).slice(0, 500);
      const prevMeta = cloneJ(S.model.meta?.measures?.[name] ?? null);
      S.model = await api("POST", "/api/measures", { name, home: t.name, expression: dax });
      let nextMeta = null;
      if (fmt != null || desc != null) {
        nextMeta = { ...(S.model.meta?.measures?.[name] || {}) };
        if (fmt != null) nextMeta.fmt = { ...(nextMeta.fmt || {}), s: fmt };
        if (desc != null) nextMeta.desc = desc;
        try { await metaEntry(name, nextMeta); }
        catch (e) { S.model = await api("DELETE", "/api/measures?name=" + encodeURIComponent(name)); renderAll(); throw e; }
      }
      aiUndo.push(measureEntry(name, t.name, dax, prevMeta, nextMeta));
      aiRedo.length = 0;
      renderAll();
    } else if (p.kind === "column") {
      const body = { table: String(pl.table), name: String(pl.name), expression: String(pl.dax) };
      if (findTable(body.table)?.columns.some((c) => c.name.toLowerCase() === body.name.toLowerCase())) throw new Error(`ya existe la columna «${body.name}»`);
      const create = () => api("POST", "/api/calc/column", body);
      const remove = () => api("DELETE", `/api/calc/column?table=${encodeURIComponent(body.table)}&name=${encodeURIComponent(body.name)}`);
      S.model = await create();
      aiUndo.push(modelEntry(`Columna «${body.name}»`, remove, create));
      aiRedo.length = 0;
      renderAll();
    } else if (p.kind === "relationship") {
      const body = { from: pl.from, to: pl.to, active: pl.active !== false, both: pl.both === true };
      const same = (a, b) => a[0] === b[0] && a[1] === b[1];
      const create = () => api("POST", "/api/relationships", body);
      const remove = () => {
        const r = S.model.relationships.findLast((x) => same(x.from, body.from) && same(x.to, body.to));
        if (!r) throw new Error("la relación ya no existe");
        return api("DELETE", "/api/relationships?i=" + r.i);
      };
      S.model = await create();
      aiUndo.push(modelEntry("Relación", remove, create));
      aiRedo.length = 0;
      renderAll();
    } else throw new Error("tipo de propuesta desconocido: " + String(p.kind));
    saveReport();
  }
  // Ctrl+Z/Ctrl+Y pasan por M5.undo/M5.redo: las medidas no están en S.report, así que se
  // deshacen aquí cuando el informe no ha cambiado desde que se aplicaron (orden LIFO correcto
  // frente a ediciones manuales del informe, que siguen yendo por el deshacer de M5).
  if (window.M5) {
    const u0 = window.M5.undo, r0 = window.M5.redo;
    let pending = null; // un Ctrl+Z/Ctrl+Y pulsado mientras otro termina espera su turno
    const move = (from, to, step, fallback) => {
      const run = () => {
        const top = from.at(-1);
        if (!top || stamp() !== top.snap) return fallback();
        // cambia de pila solo si la operación termina bien
        return top[step]().then((done) => { if (done) { from.pop(); top.snap = stamp(); to.push(top); } });
      };
      if (pending) { pending = pending.then(run); return; }
      const top = from.at(-1);
      if (!top || stamp() !== top.snap) return fallback();
      pending = Promise.resolve(run());
      const settle = () => { const last = pending; last.finally(() => { if (pending === last) pending = null; else settle(); }); };
      settle();
    };
    window.M5.undo = () => move(aiUndo, aiRedo, "undo", u0);
    window.M5.redo = () => move(aiRedo, aiUndo, "redo", r0);
  }

  function buildPreview(p, box) {
    const pl = p.payload || {};
    try {
      if (p.kind === "visual") {
        const plan = planVisual(pl);
        const pg = resolvePageIdx(pl.page);
        const d = h("div", { class: "muted" });
        d.textContent = `${PROP_KIND.visual}${plan.title ? " «" + plan.title + "»" : ""}: ${TD[plan.type].label} · página «${(S.report.pages[pg] || {}).name || pg}»`;
        box.append(d);
        const refs = [];
        for (const [k, rs] of Object.entries(pl.fields || {})) for (const r of Array.isArray(rs) ? rs : [rs]) refs.push(`${WELL_ALIAS[k] || k}: ${r}`);
        if (refs.length) { const f = h("div", { class: "muted" }); f.textContent = refs.join(" · "); box.append(f); }
        const inner = h("div", { style: "width:100%;height:100%" });
        box.append(h("div", { class: "ai-thumb" }, inner));
        drawVisual(planToVisual(plan), inner, S.tick).catch(() => {});
      } else if (p.kind === "page") {
        const plan = planPage(pl);
        const d = h("div", {}); d.textContent = `Página «${plan.name || "(sin nombre)"}» con ${plan.plans.length} visual(es)`;
        box.append(d);
        const ul = h("div", { class: "muted", style: "white-space:pre-line" });
        ul.textContent = plan.plans.map((pv, i) => `• ${i + 1}. ${TD[pv.type].label}${pv.title ? " — " + pv.title : ""}`).join("\n");
        box.append(ul);
      } else if (p.kind === "measure") {
        const d = h("div", {}); d.textContent = `Medida «${String(pl.name ?? "")}» en tabla «${String(pl.table ?? "")}"`;
        box.append(d);
        const pre = h("pre", {}, String(pl.dax ?? pl.expression ?? "")); box.append(pre);
        const ex = pl.value ?? pl.example ?? pl.example_value;
        if (ex != null) { const ev = h("div", { class: "muted" }); ev.textContent = "Valor de ejemplo: " + (typeof ex === "number" ? fmt(ex, String(pl.name || "")) : String(ex)); box.append(ev); }
        if (pl.description != null) { const dv = h("div", { class: "muted" }); dv.textContent = String(pl.description); box.append(dv); }
      }
    } catch (e) {
      const d = h("div", { class: "ai-e" }); d.textContent = "Vista previa no disponible: " + e.message; box.append(d);
    }
  }
  function showProposal(p) {
    const card = h("div", { class: "ai-prop" });
    const sum = h("div", { class: "ai-prop-s" }); sum.textContent = String((p && p.summary) ?? "(sin resumen)");
    const prev = h("div", { class: "ai-prop-v" });
    const kindOk = !!(p && typeof p === "object" && typeof p.id === "string" && p.id && PROP_KIND[p.kind]);
    const pid = p && typeof p === "object" && p.id != null ? String(p.id) : "";
    if (kindOk) buildPreview(p, prev);
    else { const d = h("div", { class: "ai-e" }); d.textContent = "Propuesta inválida: " + JSON.stringify(p ?? null).slice(0, 200); prev.append(d); }
    const st = h("span", { class: "ai-prop-t" });
    let settled = false;
    const bA = h("button", { type: "button", class: "primary", onclick: () => act(true) }, "Aplicar");
    const bD = h("button", { type: "button", onclick: () => act(false) }, "Descartar");
    const tell = (path, body) => (pid ? api("POST", `${route}/proposals/${encodeURIComponent(pid)}/${path}`, body).catch(() => {}) : Promise.resolve());
    const finish = (t, bad) => { st.textContent = t; st.classList.toggle("ai-e", !!bad); bA.disabled = bD.disabled = true; };
    const act = async (apply) => {
      if (settled) return;
      bA.disabled = bD.disabled = true;
      try {
        if (!apply) { settled = true; finish("Descartada."); tell("discarded", {}); return; }
        if (!kindOk) throw new Error("la propuesta no es válida");
        st.textContent = "Aplicando…";
        await applyProposal(p);
        settled = true; finish("Aplicado. Deshacer con Ctrl+Z."); tell("applied", { ok: true });
      } catch (e) {
        bA.disabled = bD.disabled = false; st.textContent = "Error: " + e.message; st.classList.add("ai-e");
        if (apply) tell("applied", { ok: false, error: String(e.message).slice(0, 300) });
      }
    };
    card.append(sum, prev, h("div", { class: "ai-prop-b" }, bA, bD, st));
    log.append(card); log.scrollTop = log.scrollHeight;
  }

  /* ---------- MCP: la IA del usuario trabaja en esta ventana (apagado por defecto) ---------- */
  const mcpRoute = route + "/mcp";
  let mcpOn = false, mcpTimer = null;
  const mcpBadge = h("div", { id: "mcp-badge", role: "status", hidden: true, style: "position:fixed;right:12px;bottom:30px;z-index:30;background:#8a3b00;color:#fff;border-radius:12px;padding:3px 10px;font-size:12px" }, "● Tu IA puede cambiar este informe (MCP)");
  document.body.append(mcpBadge);
  function mcpShow(on) {
    mcpOn = on; mcpBadge.hidden = !on;
    clearTimeout(mcpTimer);
    if (on) mcpTimer = setTimeout(mcpPoll, 1000);
  }
  let mcpGeneration = null;
  async function mcpPoll() {
    try {
      const { proposals, generation } = await api("GET", mcpRoute + "/pending");
      // otro informe: el historial de la IA era del anterior
      if (mcpGeneration !== null && generation !== mcpGeneration) aiUndo.length = aiRedo.length = 0;
      mcpGeneration = generation;
      for (const queued of proposals) {
        if (!mcpOn) break;
        let p, body = { ok: true };
        // el servidor valida contra lo que hay ahora: primero se le entrega el informe
        clearTimeout(saveTimer);
        await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER));
        try { p = await api("POST", `${mcpRoute}/claim/${encodeURIComponent(queued.id)}`); }
        catch (e) { toast("No se aplicó un cambio de tu IA: " + e.message, true); continue; }
        try {
          setView("report"); // Ctrl+Z solo actúa en la vista de informe
          await applyProposal(p);
          toast(`Tu IA: ${p.summary}. Ctrl+Z para deshacer.`);
        } catch (e) {
          body = { ok: false, error: String(e.message).slice(0, 120) };
          toast("No se pudo aplicar un cambio de tu IA: " + e.message, true);
        }
        if (body.ok) {
          // el informe llega al servidor antes de avisar; si falla, queda el guardado diferido
          clearTimeout(saveTimer);
          await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER)).catch(saveReport);
        }
        await api("POST", `${mcpRoute}/proposals/${encodeURIComponent(p.id)}/applied`, body).catch(() => {});
      }
    } catch { /* servidor ocupado: se reintenta */ }
    if (mcpOn) { clearTimeout(mcpTimer); mcpTimer = setTimeout(mcpPoll, 1000); }
  }
  function mcpSwitch() {
    const box = h("input", { type: "checkbox", id: "mcp-enabled", checked: mcpOn });
    box.addEventListener("change", async () => {
      try { mcpShow((await api("PUT", mcpRoute, { enabled: box.checked })).enabled); }
      catch (e) { box.checked = mcpOn; toast(e.message, true); }
    });
    return optionSwitch("Permitir que tu IA trabaje en esta ventana (MCP)", box);
  }
  api("GET", mcpRoute).then((r) => mcpShow(r.enabled), () => {});

  // Options redibuja su panel al cambiar de categoría.
  new MutationObserver(() => { addCategory(); drawSettings(); }).observe(document.body, { childList: true, subtree: true });
  load().then(sync, () => { /* p. ej. página abierta sin token de sesión */ });
  window.AIX = { open: toggle };
})();
