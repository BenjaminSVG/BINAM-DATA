"use strict";

/* Asistente IA (fase A de docs/AI.md): ajustes en Opciones y panel de chat.
   Contrato: /api/ai/{settings,key,test,chat}. La clave solo viaja por PUT /api/ai/key y no se conserva en el cliente.
   Todo texto del proveedor se pinta con textContent / nodos de texto, nunca como HTML. */
(() => {
  const CAT = "Asistente IA"; // categoría de Opciones
  const TITLE = "AI Chat"; // nombre del panel y de los botones
  // Ajustes predefinidos: solo nombre y dirección, nunca la clave. Direcciones tomadas de la documentación de cada proveedor.
  // DeepSeek documenta la ruta sin /v1, por eso va completa.
  const PRESETS = [
    ["Claude (Anthropic)", "https://api.anthropic.com/v1/messages"],
    ["OpenAI", "https://api.openai.com/v1"],
    ["Mistral", "https://api.mistral.ai/v1"],
    ["Gemini (Google)", "https://generativelanguage.googleapis.com/v1beta/openai"],
    ["DeepSeek", "https://api.deepseek.com/chat/completions"],
    ["Qwen (DashScope)", "https://dashscope-intl.aliyuncs.com/compatible-mode/v1"],
    ["Kimi (Moonshot)", "https://api.moonshot.ai/v1"],
    ["MiniMax", "https://api.minimax.io/v1"],
    ["Ollama (local)", "http://localhost:11434/v1"],
  ];
  // Programas ya instalados: Binam los usa solo como modelo de texto y sin sus herramientas.
  // El tercero no lleva nombre de producto ajeno: solo se dice, en texto corriente, qué ejecuta.
  const PROGRAMS = { codex: "Codex (ChatGPT)", opencode: "OpenCode", claude: "Programa instalado" };
  const optionText = (id) => id === "claude" ? tr("Programa instalado (ejecuta Claude Code)") : PROGRAMS[id];
  const AUP = "https://www.anthropic.com/legal/aup";
  const programWarning = "Lo que preguntes y lo que permita el nivel de datos se enviará, a través del programa elegido, a su servicio en internet. Binam desactiva las herramientas propias del programa: no puede ejecutar comandos ni leer archivos.";
  const route = "/api/ai";
  let settings = null;
  let history = []; // {role, content}; solo en memoria
  let abort = null;
  let skip = null; // mientras se espera la decisión del usuario: descarta lo que queda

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
    load().then(() => build(section), (e) => { section.textContent = tr("Asistente IA no disponible: ") + e.message; });
  }

  function build(section) {
    const s = settings, p = s.profile || {};
    const msg = h("p", { id: "ai-msg", role: "status", class: "muted" });
    const say = (t, bad) => { msg.textContent = t; msg.style.color = bad ? "light-dark(#a4262c, var(--error-ink))" : ""; };
    const enabled = h("input", { type: "checkbox", id: "ai-enabled", checked: !!s.enabled });
    const name = h("input", { type: "text", id: "ai-name", value: p.name || "" });
    const url = h("input", { type: "text", id: "ai-url", value: p.base_url || "", size: 36, placeholder: tr("https://… o http://localhost:11434") });
    const model = h("input", { type: "text", id: "ai-model", value: p.model || "" });
    const installed = (id) => !!s.programs?.[id]?.found;
    const preset = h("select", { id: "ai-preset" }, h("option", { value: "" }, tr("Personalizado")), PRESETS.map(([n], i) => h("option", { value: String(i) }, n)),
      Object.keys(PROGRAMS).map((id) => h("option", { value: id, disabled: !installed(id) }, installed(id) ? optionText(id) : optionText(id) + " — " + tr("no instalado"))));
    preset.value = String(Math.max(-1, PRESETS.findIndex(([, u]) => u === p.base_url)));
    if (preset.value === "-1") preset.value = "";
    if (PROGRAMS[p.provider]) preset.value = p.provider;
    const program = () => (PROGRAMS[preset.value] ? preset.value : null);
    let confirmProvider = false;
    let previousPreset = preset.value;
    preset.addEventListener("change", () => {
      const x = PRESETS[preset.value];
      if (preset.value && x) [name.value, url.value] = x;
      confirmProvider = false;
      const id = program();
      if (id) {
        const before = previousPreset;
        if (id !== settings.profile?.provider) {
          askPermission("Enviar datos a un programa conectado a internet", programWarning, "program",
            () => { confirmProvider = true; }, () => { preset.value = before; showProvider(); });
        }
        name.value = tr(PROGRAMS[id]);
        model.value = "";
      }
      previousPreset = preset.value;
      showProvider();
    });
    const level = h("select", { id: "ai-level" },
      h("option", { value: "schema" }, "Solo esquema"), h("option", { value: "aggregates" }, "Agregados (herramientas)"));
    level.value = s.data_level === "aggregates" ? "aggregates" : "schema";
    const maxRows = h("input", { type: "number", id: "ai-maxrows", min: 1, max: 200, step: 1, value: s.max_rows || 50 });
    const sensitive = h("input", { type: "checkbox", id: "ai-sensitive", checked: !!s.allow_sensitive });
    const sensitiveWarning = "Los valores de las columnas sensibles y los textos que los citan se enviarán al proveedor elegido. Si usas un proveedor en la nube, esos datos saldrán de tu computadora.";
    let confirmSensitive = false;
    const resetSensitive = () => { sensitive.checked = false; confirmSensitive = false; showWarn(); };
    for (const input of [name, url, preset]) input.addEventListener("change", resetSensitive);
    sensitive.addEventListener("change", () => {
      confirmSensitive = false;
      if (sensitive.checked && !settings.allow_sensitive) {
        askPermission("Enviar datos sensibles al proveedor", sensitiveWarning, "sensitive",
          () => { confirmSensitive = true; showWarn(); }, resetSensitive);
      }
      showWarn();
    });
    let confirmed = false; // el usuario aceptó el cuadro de «Agregados» al editar
    const warn = h("p", { id: "ai-warn", class: "muted" });
    const showWarn = () => {
      warn.textContent = level.value === "aggregates"
        ? sensitive.checked
          ? tr("El modelo puede ejecutar consultas DAX de solo lectura (run_dax). El proveedor puede recibir hasta max_rows filas por resultado de DAX, incluidos datos sensibles, y nunca tablas completas.")
          : tr("Nivel Agregados: además del esquema y tu mensaje, el modelo puede ejecutar consultas DAX de solo lectura (run_dax). Al proveedor se envían hasta max_rows filas por resultado de DAX (nunca tablas completas) y los nombres de las herramientas que llame. Las columnas marcadas como sensibles se excluyen.")
        : tr("Al preguntar se envía al proveedor el esquema del modelo (tablas, columnas, tipos, medidas y relaciones) y tu mensaje. Nunca se envían filas de datos.");
      maxRows.disabled = level.value !== "aggregates";
    };
    level.addEventListener("change", () => {
      if (level.value === "aggregates" && settings.data_level !== "aggregates") {
        confirmed = false;
        askAggregates(sensitive.checked, () => { confirmed = true; showWarn(); }, () => { level.value = "schema"; showWarn(); });
      }
      showWarn();
    });
    showWarn();
    const key = h("input", { type: "password", id: "ai-key", autocomplete: "off", spellcheck: "false", placeholder: s.has_key ? tr("Clave guardada (no se muestra)") : tr("Clave de API") });
    const keyState = h("span", { id: "ai-keystate", class: "muted" }, s.has_key ? tr("Clave guardada en el almacén de credenciales.") : tr("Sin clave."));
    const row = (label, el) => h("label", { class: "op-row" }, label, el);
    const programHelp = h("p", { class: "muted" });
    const login = h("pre", { id: "ai-login", style: "white-space:pre-wrap;word-break:break-all;user-select:all;margin:0;width:100%" });
    const loginHelp = h("p", { class: "muted" });
    const programBox = h("div", { id: "ai-program" }, programHelp, loginHelp, login);
    let urlRow, keyRow, keyButtons;
    const showProvider = () => {
      const id = program();
      programBox.hidden = !id;
      if (urlRow) urlRow.hidden = keyRow.hidden = keyButtons.hidden = !!id;
      programHelp.textContent = tr(programWarning) + " " + tr(id === "opencode" ? "Escribe el modelo como proveedor/modelo." : "El modelo es opcional: vacío usa el predeterminado del programa.");
      loginHelp.textContent = tr(id === "claude"
        ? "Inicia sesión en el propio programa, como siempre (orden «claude» en una terminal). Se usa la cuenta, la clave de API o el proveedor en la nube que ya tengas configurado; Binam no pide ni lee credenciales."
        : "Inicia sesión una vez: copia esta orden en PowerShell. La sesión queda en una carpeta propia de Binam Data, que Binam no lee.");
      login.hidden = id === "claude";
      login.textContent = s.programs?.[id]?.login || "";
    };
    const guard = async (f) => { try { await f(); } catch (e) { say(e.message, true); } };
    const refreshKey = () => {
      keyState.textContent = settings.has_key ? tr("Clave guardada en el almacén de credenciales.") : tr("Sin clave.");
      key.placeholder = settings.has_key ? tr("Clave guardada (no se muestra)") : tr("Clave de API");
    };
    const profile = () => ({ name: name.value.trim(), base_url: url.value.trim(), model: model.value.trim(), provider: program() || "openai_compat" });
    const save = () => guard(async () => {
      const body = { enabled: enabled.checked, profile: profile(), data_level: level.value, allow_sensitive: sensitive.checked };
      if (confirmSensitive) body.confirm_allow_sensitive = true;
      if (confirmProvider) body.confirm_provider = true;
      if (level.value === "aggregates") {
        const n = Number(maxRows.value);
        if (!Number.isInteger(n) || n < 1 || n > 200) throw new Error(tr("max_rows debe ser un entero entre 1 y 200."));
        body.max_rows = n;
        if (confirmed) body.confirm_data_level = true;
      }
      const previous = settings;
      settings = await api("PUT", route + "/settings", body);
      if (settings.allow_sensitive !== previous.allow_sensitive || settings.profile.name !== previous.profile.name || settings.profile.base_url !== previous.profile.base_url || settings.profile.provider !== previous.profile.provider) {
        if (abort) abort.abort();
        if (skip) skip();
        history = [];
        log.replaceChildren();
      }
      sensitive.checked = !!settings.allow_sensitive;
      confirmSensitive = false;
      showWarn();
      confirmed = false;
      confirmProvider = false;
      say("Ajustes guardados.");
      sync();
    });
    section.replaceChildren(
      optionSwitch(tr("Activar el Asistente IA"), enabled),
      row(tr("Proveedor"), preset), programBox, row(tr("Nombre del perfil"), name), (urlRow = row("URL base", url)), row("Modelo", model),
      row(tr("Nivel de datos"), level), row(tr("Filas máximas por resultado (1 a 200)"), maxRows),
      warn,
      optionSwitch(tr("Permitir datos sensibles en AI Chat"), sensitive),
      h("p", { class: "muted" }, tr(sensitiveWarning)),
      h("p", { id: "ai-net", class: "muted" },
        "Si la URL no es local (localhost / 127.0.0.1) hace falta activar «Permitir conexiones de red» en Configuración > Seguridad."),
      (keyRow = row(tr("Clave de API"), key)),
      (keyButtons = h("div", { class: "op-row" },
        h("button", { type: "button", id: "ai-keysave", onclick: () => guard(async () => {
          const v = key.value;
          if (!v) throw new Error(tr("Escribe una clave."));
          await api("PUT", route + "/key", { key: v });
          key.value = ""; // la clave no se queda en el DOM
          await load(); refreshKey(); sync(); say("Clave guardada.");
        }) }, "Guardar clave"),
        h("button", { type: "button", id: "ai-keydel", onclick: () => guard(async () => {
          await api("DELETE", route + "/key"); key.value = ""; await load(); refreshKey(); sync(); say("Clave eliminada.");
        }) }, "Quitar clave"), keyState)),
      h("div", { class: "op-row" },
        h("button", { type: "button", id: "ai-save", class: "primary", onclick: save }, tr("Guardar ajustes")),
        h("button", { type: "button", id: "ai-test", onclick: () => guard(async () => {
          say("Probando…");
          const r = await api("POST", route + "/test");
          say((r.ok ? tr("Conexión correcta") : tr("Error de conexión")) + (r.message ? ": " + r.message : "") + (r.latency_ms != null ? ` (${r.latency_ms} ms)` : ""), !r.ok);
        }) }, tr("Probar conexión"))),
      h("div", { class: "op-row" }, optionsContext()),
      msg,
      h("h3", { style: "margin:14px 0 2px" }, "Tu propia IA (MCP)"), mcpSwitch(),
      h("p", { class: "muted" }, tr("Lo que lea (esquema y resultados) llega a esa IA y a su proveedor. Sus cambios se aplican al momento y se deshacen con Ctrl+Z.")));
    showProvider();
  }

  function optionsContext() {
    const c = contextBox("ai-ctx"), wrap = h("div", { style: "display:flex;flex-direction:column;gap:4px;width:100%" }, c.btn, c.box);
    closeOnEsc(wrap, c);
    return wrap;
  }

  function askAggregates(sensitive, ok, cancel) {
    askPermission("Enviar agregados al proveedor", sensitive
      ? "El modelo puede ejecutar consultas DAX de solo lectura (run_dax). El proveedor puede recibir hasta max_rows filas por resultado de DAX, incluidos datos sensibles, y nunca tablas completas."
      : "El modelo podrá ejecutar consultas DAX de solo lectura sobre tus datos. Se enviarán al proveedor hasta max_rows filas por resultado de DAX, nunca tablas completas, y las columnas sensibles se excluyen. ¿Continuar?", "agg", ok, cancel);
  }

  function askPermission(title, warning, kind, ok, cancel) {
    const no = h("button", { type: "button", id: `ai-${kind}-no`, onclick: () => { cancel(); dialog.close(); } }, "Cancelar");
    const yes = h("button", { type: "button", id: `ai-${kind}-yes`, class: "primary", onclick: () => { ok(); dialog.close(); } }, "Confirmar");
    const dialog = h("dialog", { id: "ai-confirm", "aria-label": tr(title) },
      h("h2", {}, tr(title)),
      h("p", {}, tr(warning)),
      h("div", { class: "md-f" }, no, yes));
    dialog.addEventListener("keydown", (e) => { if (e.key === "Escape") e.stopPropagation(); });
    dialog.addEventListener("cancel", () => cancel());
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    no.focus();
  }

  // «Contexto enviado»: lo que GET /api/ai/context dice que viajaría en el prompt de sistema. Todo con textContent.
  // Devuelve el botón que abre y cierra, y la ventana (con su propio «Cerrar»).
  function contextBox(id, withSchema = () => true) {
    const info = h("p", { id: id + "-info", class: "muted" });
    const tools = h("p", { id: id + "-tools", class: "muted" });
    const text = h("pre", { id: id + "-text", style: "max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-word;background:light-dark(#f3f2f1, var(--surface-subtle));padding:6px;margin:0" });
    const show = (on) => { box.hidden = !on; btn.setAttribute("aria-expanded", String(on)); };
    const box = h("div", { id, hidden: true }, h("button", { type: "button", id: id + "-close", onclick: () => { show(false); btn.focus(); } }, tr("Cerrar")), info, tools, text);
    const btn = h("button", { type: "button", id: id + "-btn", "aria-expanded": "false", "aria-controls": id, onclick: async () => {
      if (!box.hidden) return show(false);
      try {
        const c = await api("GET", route + "/context?include_schema=" + withSchema());
        info.textContent = tr("Contexto enviado: {0} tablas de esquema, {1} bytes. Nivel de datos: {2}, máx. filas por resultado: {3}.", c.schema_tables, c.bytes, c.data_level === "aggregates" ? tr("agregados") : tr("solo esquema"), c.max_rows);
        tools.textContent = tr("Herramientas habilitadas: {0}", (c.tools || []).length ? c.tools.join(", ") : tr("ninguna"));
        text.textContent = c.schema_text || "";
      } catch (e) { info.textContent = tr("Contexto no disponible: ") + e.message; tools.textContent = ""; text.textContent = ""; }
      show(true);
    } }, tr("Ver contexto enviado"));
    return { btn, box, show };
  }
  // Esc cierra el contexto, no la ventana que lo contiene.
  function closeOnEsc(element, { btn, box, show }) {
    element.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || box.hidden) return;
      e.stopPropagation(); e.preventDefault();
      show(false); btn.focus();
    });
  }

  /* ---------- formato de las respuestas ----------
     La respuesta es contenido no confiable: solo se crean nodos y se rellenan con textContent. No hay enlaces, imágenes
     ni HTML: esa sintaxis se ve tal cual, así nada se carga ni se abre solo. */
  const ICONS = {
    copy: "M7 7V4h9v9h-3M4 7h9v9H4z", check: "M4 10l4 4 8-9", send: "M10 16V4M5 9l5-5 5 5",
    stop: "M6 6h8v8H6z", plus: "M10 4v12M4 10h12", down: "M10 4v12M5 11l5 5 5-5",
  };
  const icon = (name) => svg("svg", { viewBox: "0 0 20 20", width: 16, height: 16, fill: "none", stroke: "currentColor", "stroke-width": 1.6, "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" }, svg("path", { d: ICONS[name] }));

  async function copy(text) {
    try { await navigator.clipboard.writeText(text); return true; } catch { /* sin permiso: se intenta a la antigua */ }
    const t = h("textarea", { style: "position:fixed;opacity:0" });
    t.value = text; document.body.append(t); t.select();
    const ok = document.execCommand("copy");
    t.remove();
    return ok;
  }
  function copyButton(label, get) {
    const b = h("button", { type: "button", class: "ai-copy", "aria-label": tr(label), title: tr(label), onclick: async () => {
      if (!(await copy(get()))) return toast(tr("No se pudo copiar."), true);
      b.replaceChildren(icon("check")); b.title = tr("Copiado");
      setTimeout(() => { b.replaceChildren(icon("copy")); b.title = tr(label); }, 1500);
    } }, icon("copy"));
    return b;
  }

  function inline(parent, text) {
    let last = 0;
    for (const m of text.matchAll(/`([^`\n]+)`|\*\*([^\n]+?)\*\*|\*(?![\s*])([^*\n]*[^\s*])\*/g)) {
      parent.append(text.slice(last, m.index));
      if (m[1] != null) parent.append(h("code", {}, m[1]));
      else { const e = h(m[2] != null ? "strong" : "em"); inline(e, m[2] ?? m[3]); parent.append(e); }
      last = m.index + m[0].length;
    }
    parent.append(text.slice(last));
    return parent;
  }
  const FENCE = /^\s*```\s*(?:([\w+#.-]+)\s*)?$/, HEADING = /^(#{1,6})\s+(.*)$/, RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
  const ITEM = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/, QUOTE = /^\s*>\s?/, DIVIDER = /^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$/; // sobre la línea sin espacios alrededor
  const cells = (line) => line.trim().replace(/^\|/, "").replace(/\|$/, "").split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"));
  const isTable = (lines, i) => lines[i].includes("|") && /\|/.test(lines[i + 1] || "") && DIVIDER.test(lines[i + 1].trim());
  const starts = (lines, i) => [FENCE, HEADING, RULE, ITEM, QUOTE].some((re) => re.test(lines[i])) || isTable(lines, i);

  function markdown(text) {
    const lines = text.replace(/\r\n?/g, "\n").split("\n"), out = document.createDocumentFragment();
    let i = 0, m;
    while (i < lines.length) {
      const line = lines[i];
      if (!line.trim()) { i++; continue; }
      if ((m = FENCE.exec(line))) {
        const lang = m[1] || "", code = [];
        for (i++; i < lines.length && !/^\s*```\s*$/.test(lines[i]); i++) code.push(lines[i]);
        i++;
        const source = code.join("\n");
        out.append(h("div", { class: "ai-code" }, h("div", { class: "ai-code-h" }, h("span", {}, lang), copyButton("Copiar código", () => source)), h("pre", {}, h("code", {}, source))));
      } else if ((m = HEADING.exec(line))) {
        out.append(inline(h("h" + Math.min(m[1].length + 2, 6)), m[2])); i++;
      } else if (RULE.test(line)) {
        out.append(h("hr")); i++;
      } else if (isTable(lines, i)) {
        const align = cells(lines[i + 1]).map((c) => (c.endsWith(":") ? (c.startsWith(":") ? "center" : "right") : ""));
        const row = (tag, l) => h("tr", {}, cells(l).map((c, n) => inline(h(tag, align[n] ? { style: "text-align:" + align[n] } : {}), c)));
        const head = h("thead", {}, row("th", line)), body = h("tbody");
        for (i += 2; i < lines.length && lines[i].includes("|") && lines[i].trim(); i++) body.append(row("td", lines[i]));
        out.append(h("div", { class: "ai-table" }, h("table", {}, head, body)));
      } else if (QUOTE.test(line)) {
        const quoted = [];
        for (; i < lines.length && QUOTE.test(lines[i]); i++) quoted.push(lines[i].replace(QUOTE, ""));
        out.append(inline(h("blockquote"), quoted.join("\n")));
      } else if (ITEM.test(line)) {
        const open = []; // listas abiertas, de fuera hacia dentro
        for (; i < lines.length && (m = ITEM.exec(lines[i])); i++) {
          const depth = m[1].length, tag = /\d/.test(m[2]) ? "ol" : "ul";
          while (open.length > 1 && depth < open.at(-1).depth) open.pop();
          let top = open.at(-1);
          if (!top || (depth > top.depth && open.length < 4) || top.el.localName !== tag) {
            const nested = top && depth > top.depth;
            const el = h(tag, tag === "ol" ? { start: parseInt(m[2], 10) } : {});
            if (nested) top.el.lastElementChild.append(el);
            else { open.pop(); (open.at(-1)?.el.lastElementChild || out).append(el); }
            open.push((top = { depth, el }));
          }
          top.el.append(inline(h("li"), m[3]));
        }
      } else {
        const paragraph = [line];
        for (i++; i < lines.length && lines[i].trim() && !starts(lines, i); i++) paragraph.push(lines[i]);
        out.append(inline(h("p"), paragraph.join("\n")));
      }
    }
    return out;
  }

  /* ---------- panel de chat ---------- */
  const style = h("style", {}, `
    #ai-panel{width:clamp(340px,26vw,440px);min-width:300px;max-width:50vw;font-size:13px;line-height:1.5;position:relative}
    #ai-panel .pbody{overflow:hidden}
    #ai-panel [hidden]{display:none!important}
    #ai-grip{position:absolute;left:-3px;top:0;bottom:0;width:7px;cursor:col-resize;z-index:5;touch-action:none}
    #ai-grip:hover,#ai-grip:focus-visible{background:var(--accent);opacity:.5}
    #ai-panel .phead{gap:4px;padding:8px 8px 2px 14px}
    #ai-panel .phead h2{flex:1;min-width:0;white-space:nowrap}
    .ai-ib,#ai-panel .ai-copy{border:0;background:none;color:inherit;width:28px;height:28px;padding:0;border-radius:6px;display:inline-flex;align-items:center;justify-content:center;flex:none}
    .ai-ib:hover,#ai-panel .ai-copy:hover{background:var(--hover)}
    #ai-chip{align-self:flex-start;max-width:calc(100% - 20px);margin:0 10px 6px;padding:2px 10px;border-radius:12px;border:1px solid var(--line);background:var(--surface-subtle);font-size:11px;color:var(--muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;flex:none}
    #ai-setup{margin:0 10px 6px;padding:8px 12px;border:1px solid var(--line);border-radius:10px;background:var(--surface-subtle);flex:none;max-height:40%;overflow:auto}
    #ai-setup p,#ai-setup ul{margin:0 0 6px}
    #ai-setup ul{padding-left:18px}
    #ai-main{position:relative;flex:1;min-height:0;display:flex;flex-direction:column;border-top:1px solid var(--line)}
    #ai-welcome{flex:1;min-height:0;overflow:auto;padding:16px 14px;display:flex;flex-direction:column;gap:8px}
    #ai-welcome h3{margin:auto 0 0;font-size:19px;font-weight:600}
    #ai-welcome p{margin:0}
    #ai-welcome .ai-sugs{display:flex;flex-direction:column;gap:6px;margin-bottom:auto}
    #ai-welcome .ai-sug{text-align:left;padding:8px 12px;border:1px solid var(--line);border-radius:10px;background:var(--panel);color:var(--ink)}
    #ai-welcome .ai-sug:hover:not(:disabled){background:var(--hover);border-color:var(--accent)}
    #ai-welcome .ai-sug:disabled{opacity:.5;cursor:default}
    @media (max-height:800px){#ai-welcome{padding:10px 14px;gap:6px}#ai-welcome h3{font-size:16px}#ai-welcome .ai-sug{padding:4px 10px;font-size:12px}}
    #ai-log{flex:1;min-height:0;overflow:auto;padding:12px 14px;display:flex;flex-direction:column;gap:12px;overflow-wrap:anywhere}
    #ai-log:empty{display:none}
    #ai-log>*{flex:none}
    #ai-log .ai-u{align-self:flex-end;max-width:86%;white-space:pre-wrap;padding:8px 12px;border-radius:14px 14px 4px 14px;background:var(--sel)}
    #ai-log .ai-a{align-self:stretch;min-width:0;user-select:text}
    #ai-log .ai-a:empty{display:none}
    #ai-log .ai-a>p,#ai-log .ai-a>blockquote{margin:0 0 8px;white-space:pre-wrap}
    #ai-log .ai-a>blockquote{border-left:3px solid var(--line2);padding-left:10px;color:var(--muted)}
    #ai-log .ai-a h3,#ai-log .ai-a h4,#ai-log .ai-a h5,#ai-log .ai-a h6{margin:12px 0 6px;font-size:14px}
    #ai-log .ai-a h3{font-size:16px}
    #ai-log .ai-a>:first-child{margin-top:0}
    #ai-log .ai-a ul,#ai-log .ai-a ol{margin:0 0 8px;padding-left:22px}
    #ai-log .ai-a code{font-family:Consolas,monospace;font-size:12px;background:var(--surface-subtle);border-radius:4px;padding:0 4px}
    #ai-log .ai-a hr{border:0;border-top:1px solid var(--line);margin:10px 0}
    #ai-log .ai-table{overflow-x:auto;margin:0 0 8px}
    #ai-log .ai-table table{border-collapse:collapse;font-size:12px;overflow-wrap:normal}
    #ai-log .ai-table th,#ai-log .ai-table td{border:1px solid var(--line);padding:3px 8px;text-align:left}
    #ai-log .ai-table th{background:var(--surface-subtle)}
    #ai-log .ai-code{border:1px solid var(--line);border-radius:8px;overflow:hidden;margin:0 0 8px;background:var(--surface-subtle)}
    #ai-log .ai-code-h{display:flex;align-items:center;justify-content:space-between;padding:0 2px 0 10px;font-size:11px;color:var(--muted);border-bottom:1px solid var(--line)}
    #ai-log .ai-code pre{margin:0;padding:8px 10px;overflow-x:auto;overflow-wrap:normal}
    #ai-log .ai-code code{padding:0;background:none}
    #ai-log .ai-acts{display:flex;margin-top:-2px;color:var(--muted)}
    #ai-log.ai-wait::after{content:attr(data-wait);color:var(--muted);flex:none;animation:ai-pulse 1.2s ease-in-out infinite}
    @keyframes ai-pulse{50%{opacity:.35}}
    @media (prefers-reduced-motion:reduce){#ai-log.ai-wait::after{animation:none}}
    #ai-log .ai-e{color:light-dark(#a4262c, var(--error-ink))}
    #ai-log .ai-a.ai-e{border:1px solid currentColor;border-radius:8px;padding:8px 12px;white-space:pre-wrap}
    #ai-log .ai-retry{align-self:flex-start;border-radius:8px;padding:4px 14px;margin-top:-4px}
    #ai-log div.ai-t{font-size:12px;color:var(--muted)}
    #ai-log details.ai-t{font-size:12px;border:1px solid var(--line);border-radius:8px;padding:4px 10px;background:var(--surface-subtle);align-self:flex-start;max-width:100%}
    #ai-log details.ai-t.ai-tbad summary{color:light-dark(#a4262c, var(--error-ink))}
    #ai-log details.ai-t pre{margin:2px 0;white-space:pre-wrap}
    #ai-log .ai-prop{border:1px solid var(--line);border-radius:10px;padding:10px;background:var(--panel);align-self:stretch;display:flex;flex-direction:column;gap:6px}
    #ai-log .ai-prop .ai-prop-s{font-weight:600}
    #ai-log .ai-prop .ai-prop-v{font-size:12px;display:flex;flex-direction:column;gap:3px}
    #ai-log .ai-prop .ai-prop-v pre{margin:0;white-space:pre-wrap;background:var(--surface-subtle);border:1px solid var(--line);border-radius:4px;padding:4px;font-size:11px}
    #ai-log .ai-prop .ai-thumb{height:132px;overflow:hidden;border:1px solid var(--line);border-radius:4px;background:var(--panel)}
    #ai-log .ai-prop .ai-prop-b{display:flex;gap:6px;align-items:center;flex-wrap:wrap}
    #ai-log .ai-prop .ai-prop-t{font-size:11px;color:var(--muted)}
    #ai-jump{position:absolute;right:14px;bottom:8px;border-radius:50%;background:var(--panel);border:1px solid var(--line2);box-shadow:0 2px 8px rgba(0,0,0,.2)}
    #ai-ctx2{position:absolute;inset:0;z-index:3;background:var(--panel);overflow:auto;padding:10px 14px;display:flex;flex-direction:column;gap:6px}
    #ai-ctx2 p{margin:0;overflow-wrap:anywhere}
    #ai-ctx2>*{flex:none}
    #ai-ctx2-close{align-self:flex-end}
    #ai-ctx2-text{max-height:none!important;overflow:visible!important;border-radius:8px;font-size:11px}
    #ai-sent{padding:2px 14px;font-size:11px;color:var(--muted);min-height:18px;flex:none}
    #ai-panel .ai-f{flex:none;margin:0 10px;border:1px solid var(--line2);border-radius:14px;padding:6px 8px;display:flex;flex-direction:column;gap:4px;background:var(--panel)}
    #ai-panel .ai-f:focus-within{border-color:var(--accent);box-shadow:0 0 0 1px var(--accent)}
    #ai-input{resize:none;border:0;outline:0;background:none;font:inherit;padding:4px;min-height:30px;max-height:min(160px,22vh);overflow-y:auto}
    #ai-panel .ai-b{display:flex;gap:8px;align-items:center;font-size:12px;flex-wrap:wrap}
    #ai-panel .ai-b label{display:inline-flex;align-items:center;gap:4px;white-space:nowrap}
    #ai-ctx2-btn{border:0;background:none;color:var(--accent);padding:0;text-decoration:underline}
    #ai-send,#ai-cancel{width:30px;height:30px;border-radius:50%;padding:0;display:inline-flex;align-items:center;justify-content:center;margin-left:auto;flex:none}
    #ai-send:disabled{opacity:.4;cursor:default}
    #ai-cancel:not([hidden])+#ai-send{display:none!important}
    #ai-notice{margin:0;padding:4px 14px 8px;font-size:10.5px;line-height:1.35;flex:none}
  `);
  document.head.append(style);

  const log = h("div", { id: "ai-log", role: "log", "aria-live": "polite", "data-wait": tr("Pensando…") });
  const sent = h("div", { id: "ai-sent", role: "status" });
  const input = h("textarea", { id: "ai-input", rows: 1, "aria-label": tr("Mensaje para el Asistente IA"), placeholder: tr("Pregunta sobre el modelo…") });
  const schema = h("input", { type: "checkbox", id: "ai-schema", checked: true });
  const sendBtn = h("button", { type: "button", id: "ai-send", class: "primary", "aria-label": tr("Enviar"), title: tr("Enviar (Intro). Mayús+Intro: salto de línea"), onclick: () => send() }, icon("send"));
  const cancelBtn = h("button", { type: "button", id: "ai-cancel", hidden: true, "aria-label": tr("Detener respuesta"), title: tr("Detener respuesta"), onclick: () => stop() }, icon("stop"));
  const setup = h("div", { id: "ai-setup", role: "status", hidden: true });
  const chip = h("button", { type: "button", id: "ai-chip", title: tr("Proveedor y modelo. Se cambian en Opciones."), onclick: () => openOptions() });
  // Cada sugerencia envía su texto tal cual; el borrador que haya escrito el usuario se conserva.
  const SUGGESTIONS = [
    tr("Explica qué tablas, medidas y relaciones tiene este modelo."),
    tr("Sugiere tres medidas DAX útiles y explica para qué sirve cada una."),
    tr("Propón una página de resumen con los indicadores principales."),
    tr("Revisa las consultas y dime qué limpieza de datos conviene."),
  ];
  const suggestions = SUGGESTIONS.map((s) => h("button", { type: "button", class: "ai-sug", onclick: () => send(s) }, s));
  const welcome = h("div", { id: "ai-welcome" }, h("h3", {}, tr("¿En qué te ayudo?")),
    h("p", { class: "muted" }, tr("Pregunta sobre tu modelo. Los cambios se proponen y tú decides si se aplican.")),
    h("div", { class: "ai-sugs" }, suggestions));
  new MutationObserver(() => { welcome.hidden = !!log.firstChild; if (!log.firstChild) jump.hidden = true; }).observe(log, { childList: true });
  // Se sigue el final solo si el usuario está ahí; si ha subido a leer, aparece «Ir al final».
  let stick = true;
  const follow = () => { if (stick) log.scrollTop = log.scrollHeight; else jump.hidden = false; };
  const jump = h("button", { type: "button", id: "ai-jump", class: "ai-ib", hidden: true, "aria-label": tr("Ir al final"), title: tr("Ir al final"), onclick: () => { stick = true; jump.hidden = true; follow(); } }, icon("down"));
  log.addEventListener("scroll", () => { stick = log.scrollHeight - log.scrollTop - log.clientHeight < 40; jump.hidden = stick; });
  // Siempre visible, con cualquier proveedor. El enlace solo cuando se sabe cuál es su política.
  const policy = h("span");
  const notice = h("p", { id: "ai-notice", class: "muted" },
    tr("Respuestas de IA: pueden contener datos falsos o incompletos; no las des por ciertas sin comprobarlas. En asuntos de salud, legales, de dinero o empleo, que las revise una persona cualificada."), " ", policy);
  function drawPolicy(p) {
    const anthropic = p.provider === "claude" || /^https:\/\/api\.anthropic\.com([:/]|$)/i.test(p.base_url || "") && !PROGRAMS[p.provider];
    policy.replaceChildren(anthropic
      ? h("a", { href: AUP, target: "_blank", rel: "noopener noreferrer" }, tr("Política de uso del proveedor"))
      : tr("Se aplica la política de uso de tu proveedor."));
  }
  const grow = () => {
    input.style.height = "";
    if (input.scrollHeight) input.style.height = input.scrollHeight + "px";
  };
  input.addEventListener("input", grow);
  const context = contextBox("ai-ctx2", () => schema.checked);
  const stop = () => { if (abort) abort.abort(); if (skip) skip(); };
  const close = () => { panel.classList.add("off"); applyZoom(); };
  const clear = () => { stop(); history = []; log.replaceChildren(); sent.textContent = ""; context.show(false); stick = true; input.focus(); };
  const grip = h("div", { id: "ai-grip", role: "separator", tabindex: "0", "aria-orientation": "vertical", "aria-label": tr("Cambiar el ancho del panel") });
  const panel = h("aside", { class: "rpane off copilotpane", id: "ai-panel", "aria-label": TITLE }, grip, h("div", { class: "pbody" },
    h("div", { class: "phead" }, h("h2", {}, TITLE, h("span", { class: "cp-tag" }, tr("Vista previa"))),
      h("button", { type: "button", id: "ai-clear", class: "ai-ib", "aria-label": tr("Nueva conversación"), title: tr("Nueva conversación"), onclick: clear }, icon("plus")),
      h("button", { type: "button", id: "ai-close", class: "ai-ib", "aria-label": tr("Cerrar"), title: tr("Cerrar"), onclick: close }, ico("xmark", 12))),
    chip, setup, h("div", { id: "ai-main" }, welcome, log, jump, context.box), sent,
    h("div", { class: "ai-f" }, input,
      h("div", { class: "ai-b" }, h("label", {}, schema, tr("Incluir esquema")), context.btn, cancelBtn, sendBtn)),
    notice));
  $("#view-report").insertBefore(panel, $("#pane-filters"));
  closeOnEsc(panel, context);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } });

  // Ancho: arrastrando el borde o con las flechas; se recuerda en este equipo.
  const WIDTH_KEY = "binam.ai.width";
  function setWidth(w) {
    panel.style.width = Math.round(Math.max(300, Math.min(w, innerWidth / 2))) + "px";
    try { localStorage.setItem(WIDTH_KEY, parseInt(panel.style.width, 10)); } catch { /* almacenamiento bloqueado */ }
    grow(); applyZoom();
  }
  try { const w = Number(localStorage.getItem(WIDTH_KEY)); if (w >= 300) panel.style.width = w + "px"; } catch { /* almacenamiento bloqueado */ }
  grip.addEventListener("pointerdown", (e) => { e.preventDefault(); grip.setPointerCapture(e.pointerId); });
  grip.addEventListener("pointermove", (e) => { if (grip.hasPointerCapture(e.pointerId)) setWidth(panel.getBoundingClientRect().right - e.clientX); });
  grip.addEventListener("keydown", (e) => {
    const step = { ArrowLeft: 20, ArrowRight: -20 }[e.key];
    if (step) { e.preventDefault(); e.stopPropagation(); setWidth(panel.getBoundingClientRect().width + step); }
  });

  const shortcut = h("button", { id: "ai-open", type: "button", onclick: () => toggle() }, TITLE);
  $(".statusbar").insertBefore(shortcut, $(".statusbar .st-sp"));

  const openOptions = () => { ACT.options(); setTimeout(() => $("#ai-cat")?.click(), 0); };
  // Codex y el programa que ejecuta Claude Code traen un modelo predeterminado; los demás necesitan uno.
  const hasModel = () => !!(settings?.profile?.model || ["codex", "claude"].includes(settings?.profile?.provider));
  const ready = () => !!(settings && settings.enabled && hasModel());
  // Qué falta para usar el chat. Sin activar o sin modelo no se puede enviar; clave y red solo se avisan.
  function drawSetup() {
    const s = settings || {}, p = s.profile || {};
    drawPolicy(p);
    const program = !!PROGRAMS[p.provider];
    const remote = program || !!p.base_url && !/^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])([:/]|$)/i.test(p.base_url);
    const missing = [
      !s.enabled && tr("Activar el Asistente IA."),
      !hasModel() && tr("Elegir un proveedor e indicar el modelo."),
      remote && !program && !s.has_key && tr("Guardar la clave de API del proveedor."),
      remote && !s.network_allowed && tr("Permitir conexiones de red en Configuración > Seguridad."),
    ].filter(Boolean);
    setup.hidden = !missing.length;
    setup.replaceChildren(h("p", {}, tr("Para usar AI Chat falta:")), h("ul", {}, missing.map((t) => h("li", {}, t))),
      h("button", { type: "button", id: "ai-setup-options", class: "primary", onclick: openOptions }, tr("Abrir Opciones")));
    chip.hidden = !hasModel();
    chip.textContent = [p.name, p.model || tr("modelo predeterminado")].filter(Boolean).join(" · ");
    input.disabled = !ready(); sendBtn.disabled = !ready() || !!abort;
    for (const b of suggestions) b.disabled = !ready();
  }
  function sync() {
    shortcut.hidden = !(settings && settings.enabled);
    drawSetup();
  }
  async function toggle() {
    if (S.view === "report" && !panel.classList.contains("off")) { close(); return; }
    setView("report");
    panel.classList.remove("off", "collapsed"); applyZoom();
    try { await load(); } catch (e) { toast(e.message, true); }
    sync(); grow();
    if (ready()) input.focus();
  }
  ACT.assistant = ACT.copilot = toggle;

  function addMsg(cls, text) {
    const d = h("div", { class: cls });
    d.textContent = text;
    log.append(d); follow();
    return d;
  }
  // Mientras hay una respuesta o una propuesta pendiente: «Detener» en lugar de «Enviar».
  function busy(on) {
    sendBtn.disabled = on || !ready(); cancelBtn.hidden = !on;
    log.setAttribute("aria-busy", String(on));
  }

  function explain(status, detail) {
    if (status === 401) return tr("El proveedor rechazó la clave (401). Revísala en Opciones > Asistente IA.");
    if (status === 403) return /red/i.test(detail || "") ? tr("Red no permitida (403). Activa «Permitir conexiones de red» en Configuración > Seguridad o usa una URL local.") : tr("Acceso denegado (403)") + (detail ? ": " + tr(detail) : "");
    if (status === 429) return tr("Demasiadas peticiones (429). Espera un momento e inténtalo de nuevo.");
    return detail ? tr(detail) : "Error " + status;
  }

  async function send(suggestion) {
    const text = (suggestion ?? input.value).trim();
    if (!text || abort || skip || !ready()) return;
    if (suggestion == null) { input.value = ""; grow(); }
    sent.textContent = ""; context.show(false);
    $("#ai-retry", log)?.remove();
    history.push({ role: "user", content: text });
    stick = true;
    await turn(history, addMsg("ai-u", text), schema.checked);
  }

  async function turn(conversation, question, include) {
    const spoken = [];
    let body = { messages: conversation.slice(-99), include_schema: include }; // el servidor admite 100 como máximo
    let resumed = false;
    for (;;) {
      const r = await stream(body);
      if (history !== conversation) return;
      if (r.text) spoken.push(r.text);
      // un turno reanudado no se puede repetir: sus cambios ya están aplicados
      if (r.failed && !resumed) offerRetry(conversation, question, include);
      if (!r.actions || !(await decide(r.actions))) break;
      resumed = true;
      body = { resume: r.actions.turn }; // el modelo ve qué se aplicó y sigue
    }
    if (spoken.length) conversation.push({ role: "assistant", content: spoken.join("\n") });
  }

  function offerRetry(conversation, question, include) {
    log.append(h("button", { type: "button", id: "ai-retry", class: "ai-retry", onclick: () => {
      if (abort || skip || !ready() || history !== conversation) return;
      while (question.nextSibling) question.nextSibling.remove();
      while (conversation.at(-1)?.role === "assistant") conversation.pop();
      sent.textContent = ""; stick = true;
      turn(conversation, question, include);
    } }, tr("Reintentar")));
    follow();
  }

  // Cada acción se valida contra lo que hay ahora y espera su botón. Devuelve false si el usuario lo corta.
  async function decide({ turn, calls }) {
    let stopped = false, discard = null;
    skip = () => { stopped = true; if (discard) discard(); };
    busy(true);
    try {
      for (const c of calls) {
        if (stopped) break;
        // el servidor valida contra el informe: primero se le entrega el de la ventana
        clearTimeout(saveTimer);
        await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER));
        const r = await api("POST", route + "/actions", { turn, call: String(c.id) });
        if (stopped) break;
        if (r.done) { addMsg("ai-t", tr("Ejecutó {0}", String(c.name))); continue; }
        if (!r.proposal) { addMsg("ai-a ai-e", tr("AI Chat pidió un cambio que no es posible: ") + tr(r.error)); continue; }
        await new Promise((done) => { discard = showProposal({ ...r.proposal, turn, call: String(c.id) }, done); });
        discard = null;
      }
    } catch (e) { stopped = true; addMsg("ai-a ai-e", e.message); }
    skip = null; busy(false);
    return !stopped;
  }

  async function stream(body) {
    // una burbuja por tramo de texto; el formato se repinta como mucho una vez por fotograma
    let out = null, frame = 0;
    const outs = [], calls = new Map(), dirty = new Set();
    const bubble = () => { out = addMsg("ai-a", ""); out.raw = ""; outs.push(out); };
    const paint = () => { frame = 0; for (const o of dirty) o.replaceChildren(markdown(o.raw)); dirty.clear(); follow(); };
    const waiting = (on) => { log.classList.toggle("ai-wait", on); follow(); };
    bubble();
    let actions = null;
    const ctl = abort = new AbortController();
    busy(true); waiting(true);
    let acc = "", failed = null;
    try {
      const r = await fetch(route + "/chat", {
        method: "POST", signal: ctl.signal,
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!r.ok) {
        const j = await r.json().catch(() => ({}));
        throw new Error(explain(r.status, j.error));
      }
      const reader = r.body.getReader(), dec = new TextDecoder();
      let buf = "";
      const handle = (line) => {
        if (!line.startsWith("data:")) return;
        let ev; try { ev = JSON.parse(line.slice(5).trim()); } catch { return; }
        if (typeof ev.delta === "string" && ev.delta) {
          if (!out) bubble();
          out.raw += ev.delta; acc += ev.delta; dirty.add(out);
          waiting(false);
          frame ||= requestAnimationFrame(paint);
        }
        if (ev.tool_call && typeof ev.tool_call === "object") {
          const tc = ev.tool_call, name = String(tc.name), sum = h("summary", {});
          sum.textContent = tr("Ejecutando {0}…", name);
          const det = h("details", { class: "ai-t" }, sum);
          const pre = h("pre", {}); pre.textContent = "args: " + JSON.stringify(tc.args == null ? {} : tc.args);
          det.append(pre);
          log.append(det); waiting(true);
          calls.set(String(tc.id), { name, det, sum, pre });
          out = null; // el texto posterior va en un mensaje nuevo, tras la línea de la herramienta
        }
        if (ev.tool_result && typeof ev.tool_result === "object") {
          const res = ev.tool_result, c = calls.get(String(res.id));
          if (c) {
            const bad = res.ok === false || !!res.error;
            c.sum.textContent = bad ? tr("Error en {0}: {1}", c.name, res.error == null ? "error" : String(res.error))
              : tr("Ejecutó {0}: {1} filas, truncado: {2}", c.name, res.rows == null ? 0 : res.rows, res.truncated ? tr("sí") : "no");
            c.det.classList.toggle("ai-tbad", bad);
            if (Array.isArray(res.columns)) c.pre.textContent += "\n" + tr("columnas: ") + res.columns.map(String).join(", ");
          }
        }
        if (ev.actions && Array.isArray(ev.actions.calls)) actions = ev.actions;
        if (ev.error) failed = tr(String(ev.error));
        if (ev.done && ev.sent) {
          const n = Number(ev.sent.tool_calls) || 0;
          sent.textContent = n > 0
            ? tr("Enviado: {0} tablas de esquema, {1} bytes, {2} llamadas a herramientas, {3} filas enviadas al proveedor.", ev.sent.schema_tables, ev.sent.bytes, n, Number(ev.sent.rows_sent) || 0)
            : tr("Enviado: {0} tablas de esquema, {1} bytes (sin filas).", ev.sent.schema_tables, ev.sent.bytes);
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
      // TypeError: fetch o la lectura no llegaron al servidor local
      failed = e.name === "AbortError" ? null : e.name === "TypeError" ? tr("Se perdió la conexión con Binam Data.") : e.message;
      if (e.name === "AbortError") sent.textContent = tr("Cancelado.");
    } finally {
      abort = null; busy(false); waiting(false);
    }
    cancelAnimationFrame(frame); paint();
    for (const o of outs) {
      if (!o.raw) o.remove();
      else o.append(h("div", { class: "ai-acts" }, copyButton("Copiar mensaje", () => o.raw)));
    }
    if (failed) addMsg("ai-a ai-e", failed).setAttribute("role", "alert");
    follow();
    return { text: acc, failed: !!failed, actions: failed || ctl.signal.aborted ? null : actions };
  }

  /* ---------- fase C: propuestas con vista previa, Aplicar/Descartar y deshacer ----------
     El servidor solo propone; aquí se valida el payload contra el modelo abierto y solo el botón
     «Aplicar» crea el visual/página/medida reutilizando las funciones de edición de siempre
     (addVisual, addPage, place_field, POST /api/measures), en una sola entrada de deshacer. */
  const PROP_KIND = { visual: "Visual", page: "Página", measure: "Medida", column: "Columna", relationship: "Relación", query: "Consulta", open_file: "Abrir archivo", save: "Guardar archivo" };
  const CLEANUP = {
    remove_duplicates: "quitar duplicados", remove_empty: "quitar filas vacías", fill_empty: "rellenar vacíos",
    change_type: "cambiar el tipo de una columna", rename_column: "cambiar el nombre de una columna",
    remove_columns: "quitar columnas", trim_text: "recortar espacios", clean_text: "quitar caracteres de control",
    replace_values: "reemplazar valores", filter_rows: "filtrar filas", split_column: "dividir una columna",
    undo_query_step: "quitar el último paso",
  };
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
    if (!spec || typeof spec !== "object" || Array.isArray(spec)) throw new Error(tr("visual inválido"));
    const type = String(spec.type || "");
    if (!TD[type]) throw new Error(`tipo de visual desconocido: ${type || "(vacío)"}`);
    const fields = spec.fields == null ? {} : spec.fields;
    if (typeof fields !== "object" || Array.isArray(fields)) throw new Error(tr("fields debe ser un objeto"));
    const items = [];
    for (const [k0, refs] of Object.entries(fields)) {
      const key = WELL_ALIAS[k0] || k0, w = wellDef(type, key);
      if (!w) throw new Error(`«${TD[type].label}» no admite el campo «${k0}»`);
      for (const r of Array.isArray(refs) ? refs : [refs]) {
        const f = resolveField(r);
        if (w[3] === "col" ? f.kind !== "column" : !isValField(f)) throw new Error(`«${TD[type].label}» no admite ${f.kind === "measure" ? tr("la medida") : tr("la columna")} «${f.name || f.column}» en «${w[1]}»`);
        items.push([key, f, w[2]]);
      }
    }
    const pos = spec.position;
    let p = null;
    if (pos != null) {
      if (typeof pos !== "object") throw new Error(tr("posición inválida"));
      p = { x: +pos.x, y: +pos.y, w: +pos.w, h: +pos.h };
      if (![p.x, p.y, p.w, p.h].every((n) => isFinite(n))) throw new Error(tr("posición inválida"));
    }
    const title = spec.title == null ? "" : String(spec.title).slice(0, 500);
    return { type, title, pos: p, items, text: spec.text == null ? "" : String(spec.text) };
  }
  function planPage(spec) {
    if (!spec || typeof spec !== "object" || Array.isArray(spec)) throw new Error(tr("página inválida"));
    const vs = spec.visuals == null ? [] : spec.visuals;
    if (!Array.isArray(vs)) throw new Error(tr("visuals debe ser una lista"));
    if (vs.length > 12) throw new Error(tr("máximo 12 visuales por página"));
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
  function measureEntry(name, home, dax, prevMeta, nextMeta, previous) {
    const snap = stamp();
    return {
      snap,
      async undo() {
        try {
          S.model = previous
            ? await api("POST", "/api/measures", { name: previous.name, home: previous.home, expression: previous.expression })
            : await api("DELETE", "/api/measures?name=" + encodeURIComponent(name));
          await metaEntry(name, prevMeta);
          renderAll(); toast(tr("Medida «{0}» eliminada", name));
          return true;
        } catch (e) { toast(e.message, true); return false; }
      },
      async redo() {
        try {
          S.model = await api("POST", "/api/measures", { name, home, expression: dax });
          if (nextMeta) await metaEntry(name, nextMeta);
          renderAll(); toast(tr("Medida «{0}» restaurada", name));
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
  // eliminaciones de tablas y columnas: comparten la pila de deshacer del modelo
  window.modelUndoable = (redo) => (redo ? aiRedo : aiUndo).length > 0;
  window.pushModelUndo = (undo, redo) => {
    const step = (run) => async () => { try { await run(); return true; } catch (e) { toast(e.message, true); return false; } };
    aiUndo.push({ snap: stamp(), undo: step(undo), redo: step(redo) });
    aiRedo.length = 0;
    $("#btn-undo")?.classList.remove("dis");
  };
  // la limpieza cambia la consulta y también los datos cargados: se vuelve a pedir el modelo
  async function showCleaned(q) {
    if (q.virtual) GDX.dirty.on = true;
    else receiveQueryEdit(q);
    S.model = await api("GET", "/api/model");
    renderAll();
  }
  async function applyProposal(p) {
    if (!S.report || !S.model) throw new Error(tr("el informe no está cargado"));
    const pl = p.payload;
    if (p.kind === "open_file" || p.kind === "save") {
      if (p.kind === "save" && PQ.dirty) throw new Error(tr("Aplica o descarta antes los cambios de Binam Queries."));
      clearTimeout(saveTimer);
      await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER));
      const r = await api("POST", route + "/actions", { turn: p.turn, call: p.call, apply: true });
      if (r.error) throw new Error(tr(r.error));
      if (p.kind === "open_file") {
        if (!pl.add) {
          PQ.dirty = false;
          S.page = 0;
          S.sel = S.cross = null;
          aiUndo.length = aiRedo.length = 0;
          window.TRUST?.banner(null);
        }
        await loadAll();
        if (!pl.add) {
          if (/\.(binam|openbi|pbix)$/i.test(pl.path)) projectFile(pl.path);
          else { S.file = null; S.confirmOverwrite = null; }
          GDX.dirty.on = false;
        } else GDX.dirty.on = true;
      } else if (/\.binam$/i.test(pl.path)) {
        projectFile(pl.path, true);
        GDX.dirty.on = false;
      }
      return;
    }
    if (p.kind === "visual") {
      const plan = planVisual(pl); // valida todo antes de tocar el informe
      const pi = resolvePageIdx(pl && pl.page);
      const prev = S.page; S.page = pi;
      try { applyPlan(addVisual(plan.type), plan); } finally { S.page = prev; }
      setView("report"); renderAll();
    } else if (p.kind === "page") {
      const plan = planPage(pl); // valida todos los visuales antes de crear la página
      const old = S.report.pages.findIndex((pg) => pg.name.toLowerCase() === plan.name.toLowerCase());
      if (old >= 0 && pl.replace !== true) throw new Error(tr("El objeto cambió desde la propuesta."));
      addPage();
      const pg = page();
      if (plan.name) pg.name = plan.name;
      for (const pv of plan.plans) applyPlan(addVisual(pv.type), pv);
      if (old >= 0) {
        S.report.pages.pop();
        pg.id = S.report.pages[old].id;
        S.report.pages[old] = pg;
        S.page = old;
      }
      setView("report"); renderAll();
    } else if (p.kind === "measure") {
      if (!pl || typeof pl !== "object") throw new Error(tr("payload de medida inválido"));
      const name = String(pl.name || "").trim(), home = String(pl.table || "").trim(), dax = String(pl.dax ?? pl.expression ?? "").trim();
      if (!name) throw new Error(tr("la medida necesita un nombre"));
      if (!dax) throw new Error(tr("la medida necesita una expresión DAX"));
      const t = findTable(home); if (!t) throw new Error(`no existe la tabla «${home}»`);
      const previous = (S.model.measures || []).find((m) => m.name.toLowerCase() === name.toLowerCase());
      if (previous && pl.replace !== true) throw new Error(tr("El objeto cambió desde la propuesta."));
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
        catch (e) {
          S.model = previous
            ? await api("POST", "/api/measures", { name: previous.name, home: previous.home, expression: previous.expression })
            : await api("DELETE", "/api/measures?name=" + encodeURIComponent(name));
          renderAll();
          throw e;
        }
      }
      aiUndo.push(measureEntry(name, t.name, dax, prevMeta, nextMeta, previous));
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
        if (!r) throw new Error(tr("la relación ya no existe"));
        return api("DELETE", "/api/relationships?i=" + r.i);
      };
      S.model = await create();
      aiUndo.push(modelEntry("Relación", remove, create));
      aiRedo.length = 0;
      renderAll();
    } else if (p.kind === "query") {
      // los pasos de limpieza los ejecuta el servidor; el deshacer vuelve a la consulta anterior
      if (PQ.dirty) throw new Error(tr("Aplica o descarta antes los cambios de Binam Queries."));
      const r = await api("POST", route + "/actions", { turn: p.turn, call: p.call, apply: true });
      if (r.error) throw new Error(tr(r.error));
      const restore = async (q) => {
        await api("POST", "/api/queries", { name: q.name, m: q.m, group: q.group, noload: q.noload, load: false, ...(q.virtual ? { virtual: true } : {}), ...(q.storage ? { storage: q.storage } : {}) });
        await showCleaned(q);
      };
      await showCleaned(r.query);
      window.pushModelUndo(() => restore(r.previous), () => restore(r.query));
      toast(tr("Se modificó un paso de Binam Queries y los datos cargados."));
    } else throw new Error(tr("tipo de propuesta desconocido: ") + String(p.kind));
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
        d.textContent = `${PROP_KIND.visual}${plan.title ? tr(" «") + plan.title + "»" : ""}: ${TD[plan.type].label} · página «${(S.report.pages[pg] || {}).name || pg}»`;
        box.append(d);
        const refs = [];
        for (const [k, rs] of Object.entries(pl.fields || {})) for (const r of Array.isArray(rs) ? rs : [rs]) refs.push(`${WELL_ALIAS[k] || k}: ${r}`);
        if (refs.length) { const f = h("div", { class: "muted" }); f.textContent = refs.join(" · "); box.append(f); }
        const inner = h("div", { style: "width:100%;height:100%" });
        box.append(h("div", { class: "ai-thumb" }, inner));
        drawVisual(planToVisual(plan), inner, S.tick).catch(() => {});
      } else if (p.kind === "page") {
        const plan = planPage(pl);
        const d = h("div", {}); d.textContent = tr("Página «{0}» con {1} visual(es)", plan.name || tr("(sin nombre)"), plan.plans.length);
        box.append(d);
        const ul = h("div", { class: "muted", style: "white-space:pre-line" });
        ul.textContent = plan.plans.map((pv, i) => `• ${i + 1}. ${TD[pv.type].label}${pv.title ? " — " + pv.title : ""}`).join("\n");
        box.append(ul);
      } else if (p.kind === "query") {
        const args = Object.entries(pl.args || {}).map(([k, v]) => `${k}: ${JSON.stringify(v)}`);
        if (args.length) box.append(h("pre", {}, args.join("\n")));
      } else if (p.kind === "column") {
        box.append(h("pre", {}, String(pl.dax ?? "")));
      } else if (p.kind === "measure") {
        const d = h("div", {}); d.textContent = tr("Medida «{0}» en tabla «{1}\"", String(pl.name ?? ""), String(pl.table ?? ""));
        box.append(d);
        const pre = h("pre", {}, String(pl.dax ?? pl.expression ?? "")); box.append(pre);
        const ex = pl.value ?? pl.example ?? pl.example_value;
        if (ex != null) { const ev = h("div", { class: "muted" }); ev.textContent = tr("Valor de ejemplo: ") + (typeof ex === "number" ? fmt(ex, String(pl.name || "")) : String(ex)); box.append(ev); }
        if (pl.description != null) { const dv = h("div", { class: "muted" }); dv.textContent = String(pl.description); box.append(dv); }
      }
    } catch (e) {
      const d = h("div", { class: "ai-e" }); d.textContent = tr("Vista previa no disponible: ") + e.message; box.append(d);
    }
  }
  function sentence(p) {
    const pl = (p && p.payload) || {}, ref = (a) => (Array.isArray(a) ? `${a[0]}[${a[1]}]` : String(a));
    switch (p && p.kind) {
      case "open_file": return pl.add
        ? tr("Añadir datos del archivo «{0}».", pl.path)
        : tr("Abrir «{0}». Se descartarán los cambios sin guardar del informe actual.", pl.path);
      case "save": return (pl.replace ? tr("Guardar y reemplazar el archivo «{0}».", pl.path) : tr("Guardar en «{0}».", pl.path))
        + (pl.include_sensitive ? " " + tr("El archivo puede incluir datos sensibles.") : "")
        + (pl.open ? " " + tr("Se abrirá el archivo guardado en otra ventana.") : "");
      case "measure": if (pl.replace) return tr("Reemplazar la medida «{0}» en la tabla «{1}».", String(pl.name), String(pl.table));
        return tr("Crear la medida «{0}» en la tabla «{1}».", String(pl.name), String(pl.table));
      case "column": return tr("Crear la columna calculada «{0}» en la tabla «{1}».", String(pl.name), String(pl.table));
      case "relationship": return tr("Relacionar {0} con {1}.", ref(pl.from), ref(pl.to));
      case "page": if (pl.replace) return tr("Reemplazar la página «{0}» con {1} visual(es).", String(pl.name), (pl.visuals || []).length);
        return tr("Crear la página «{0}» con {1} visual(es).", String(pl.name), (pl.visuals || []).length);
      case "visual": return tr("Añadir un visual al informe.");
      case "query": return tr("Limpiar la consulta «{0}»: {1}.", String(pl.query), tr(CLEANUP[pl.operation] || String(pl.operation)));
      default: return "";
    }
  }
  // Devuelve la función que la descarta; `done` avisa cuando queda resuelta y el servidor lo sabe.
  function showProposal(p, done) {
    const card = h("div", { class: "ai-prop" });
    const sum = h("div", { class: "ai-prop-s" }); sum.textContent = String((p && p.summary) ?? tr("(sin resumen)"));
    const prev = h("div", { class: "ai-prop-v" });
    const kindOk = !!(p && typeof p === "object" && typeof p.id === "string" && p.id && PROP_KIND[p.kind]);
    const pid = p && typeof p === "object" && p.id != null ? String(p.id) : "";
    const say = h("div", {}, tr("AI Chat quiere: ") + sentence(p));
    if (kindOk) buildPreview(p, prev);
    else { const d = h("div", { class: "ai-e" }); d.textContent = tr("Propuesta inválida: ") + JSON.stringify(p ?? null).slice(0, 200); prev.append(d); }
    const st = h("span", { class: "ai-prop-t" });
    let settled = false;
    const bA = h("button", { type: "button", class: "primary", onclick: () => act(true) }, tr("Aplicar"));
    const bD = h("button", { type: "button", onclick: () => act(false) }, "Descartar");
    const tell = (path, body) => (pid ? api("POST", `${route}/proposals/${encodeURIComponent(pid)}/${path}`, body).catch(() => {}) : Promise.resolve());
    const finish = (t, bad) => { st.textContent = t; st.classList.toggle("ai-e", !!bad); bA.disabled = bD.disabled = true; };
    const act = async (apply) => {
      if (settled) return;
      settled = true; bA.disabled = bD.disabled = true;
      try {
        if (!apply) { finish(tr("Descartada.")); await tell("discarded", {}); return; }
        if (!kindOk) throw new Error(tr("la propuesta no es válida"));
        st.textContent = tr("Aplicando…");
        await applyProposal(p);
        const file = p.kind === "save" || p.kind === "open_file";
        finish(file ? tr("Aplicado.") : tr("Aplicado. Deshacer con Ctrl+Z."));
        if (!file && p.kind !== "query") await tell("applied", { ok: true }); // la limpieza ya la anotó el servidor
      } catch (e) {
        // un cambio que falla queda resuelto: el modelo lo sabe y puede proponer otro
        finish("Error: " + e.message, true);
        await tell("applied", { ok: false, error: String(e.message).slice(0, 250) });
      } finally {
        done();
      }
    };
    card.append(say, ...(sum.textContent ? [sum] : []), prev, h("div", { class: "ai-prop-b" }, bA, bD, st));
    log.append(card); follow();
    return () => act(false);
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
        if (queued.kind === "query" && (S.view === "pq" || PQ.dirty)) continue;
        let p, body = { ok: true };
        // el servidor valida contra lo que hay ahora: primero se le entrega el informe
        clearTimeout(saveTimer);
        await api("PUT", "/api/report", JSON.stringify(S.report, REPORT_REPLACER));
        if (queued.kind === "query" && (S.view === "pq" || PQ.dirty)) continue;
        try { p = await api("POST", `${mcpRoute}/claim/${encodeURIComponent(queued.id)}`); }
        catch (e) { toast(tr("No se aplicó un cambio de tu IA: ") + e.message, true); continue; }
        if (p.kind === "query") {
          await showCleaned(p.query);
          toast(tr("Se modificó un paso de Binam Queries y los datos cargados."));
          continue;
        }
        try {
          setView("report"); // Ctrl+Z solo actúa en la vista de informe
          await applyProposal(p);
          toast(tr("Tu IA: {0}. Ctrl+Z para deshacer.", p.summary));
        } catch (e) {
          body = { ok: false, error: String(e.message).slice(0, 120) };
          toast(tr("No se pudo aplicar un cambio de tu IA: ") + e.message, true);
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
    return optionSwitch(tr("Permitir que tu IA trabaje en esta ventana (MCP)"), box);
  }
  api("GET", mcpRoute).then((r) => mcpShow(r.enabled), () => {});

  // Options redibuja su panel al cambiar de categoría.
  new MutationObserver(() => { addCategory(); drawSettings(); }).observe(document.body, { childList: true, subtree: true });
  load().then(sync, () => { /* p. ej. página abierta sin token de sesión */ });
  window.AIX = { open: toggle };
})();
