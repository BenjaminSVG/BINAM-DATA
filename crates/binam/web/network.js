"use strict";

(() => {
  const route = "/api/settings/network";
  const credRoute = "/api/network/credentials";
  const mapChanges = typeof BroadcastChannel === "function" ? new BroadcastChannel("binam-map-settings") : null;
  const shortcut = h("button", {
    id: "network-shortcut", type: "button", hidden: true,
    onclick: () => ACT.options("Seguridad"),
  });
  $(".statusbar").insertBefore(shortcut, $(".statusbar .st-sp"));
  let status;

  const mcpRoute = "/api/settings/mcp";
  // Solo el usuario, desde esta ventana, da permisos al conector MCP.
  const MCP_PERMISSIONS = [
    ["save_sensitive", "mcp-save-sensitive", tr("Permitir que el conector MCP guarde datos sensibles"), tr("Guardar datos sensibles por MCP"),
      tr("La IA conectada por MCP podrá guardar archivos que contienen los valores de las columnas marcadas como sensibles.")],
    ["replace_files", "mcp-replace-files", tr("Permitir que el conector MCP reemplace archivos"), tr("Reemplazar archivos por MCP"),
      tr("La IA conectada por MCP podrá sustituir archivos .binam que ya existen en sus carpetas (se guarda una copia .bak).")],
  ];
  async function drawMcp(section) {
    let allowed;
    try { allowed = await api("GET", mcpRoute); } catch { return; }
    if (!section.isConnected) return;
    $("#mcp-settings", section)?.remove();
    const row = ([field, id, label, title, message]) => {
      const save = (value) => api("POST", mcpRoute, { [field]: value, confirmed: value });
      const toggle = h("input", {
        type: "checkbox", checked: allowed[field], id,
        onchange: async (event) => {
          const allow = event.target.checked;
          event.target.checked = !allow;
          const apply = async () => { await save(allow); await drawMcp(section); };
          if (allow) {
            confirm(title, message, apply);
          } else {
            try { await apply(); } catch (error) { toast(error.message, true); }
          }
        },
      });
      return optionSwitch(label, toggle);
    };
    section.append(h("div", { id: "mcp-settings" }, ...MCP_PERMISSIONS.map(row)));
  }

  async function refresh() {
    const next = await api("GET", route);
    if (JSON.stringify(next) === JSON.stringify(status)) return;
    status = next;
    await refreshMapSettings();
    shortcut.hidden = status.blocked_attempts === 0;
    shortcut.textContent = tr("Intentos de red bloqueados: {0}", status.blocked_attempts);
    draw();
  }

  async function refreshMapSettings(force = false) {
    const before = await LiveMaps.settings();
    const after = await LiveMaps.refresh(force);
    if ((force || JSON.stringify(before) !== JSON.stringify(after)) && S.report) renderCanvas();
  }

  if (mapChanges) mapChanges.onmessage = () => refreshMapSettings(true).then(draw);

  window.approveMapProvider = (provider) => {
    const { name } = MAP_PROVIDERS[provider];
    return confirm(tr("Conectar mapa a ") + name,
      name + tr(" recibirá tu dirección IP y las zonas y niveles de zoom que mires. La ubicación se resuelve en este equipo. La aprobación dura esta sesión."),
      async () => {
        await api("POST", "/api/maps/origin", { confirmed: true, provider });
        await refreshMapSettings();
        mapChanges?.postMessage("changed");
      });
  };

  async function drawMapSettings(section) {
    const settings = await LiveMaps.settings();
    if (!section.isConnected || !settings.provider) return;
    const provider = h("select", { id: "maps-provider", "aria-label": tr("Proveedor de mapas") },
      h("option", { value: "offline" }, tr("Sin conexión")), h("option", { value: "arcgis" }, "ArcGIS"),
      h("option", { value: "azure" }, "Azure Maps"));
    provider.value = settings.provider || "offline";
    const area = h("section", { id: "online-map-settings" }, h("h3", {}, tr("Mapas en línea")),
      h("label", { for: "maps-provider" }, tr("Proveedor de mapas")), provider);
    $("#online-map-settings", section)?.remove();
    section.append(area);
    const update = async (action) => {
      try {
        await action();
        await refreshMapSettings(true);
        mapChanges?.postMessage("changed");
        draw();
      } catch (error) {
        provider.value = settings.provider || "offline";
        toast(error.message, true);
      }
    };
    provider.onchange = () => update(() => api("PUT", "/api/maps/settings", { provider: provider.value }));
    const mapProvider = MAP_PROVIDERS[settings.provider];
    if (!mapProvider) return;
    const { name, limit } = mapProvider;
    const keyId = settings.provider + "-key", keyPath = "/api/maps/key/" + settings.provider;
    const key = h("input", {
      id: keyId, type: "password", autocomplete: "off", spellcheck: false,
      maxlength: 2560, disabled: !settings.allow_network, "aria-label": tr("Clave de ") + name,
    });
    if (settings.provider === "azure") {
      area.append(h("p", {}, tr("Azure puede cobrar por el uso de tu cuenta. El consumo en otros equipos se cuenta en Azure.")));
    }
    area.append(
      h("p", {}, tr("El límite de ") + limit + tr(" teselas al mes solo cuenta las solicitudes de este equipo.")),
      h("p", { role: "status" }, settings.has_key ? "Clave de " + name + " guardada." : tr("Sin clave de ") + name + " guardada."),
      h("label", { for: keyId }, tr("Clave de ") + name), key,
      h("button", { type: "button", disabled: !settings.allow_network, onclick: () => {
        const request = new Blob([key.value], { type: "application/octet-stream" });
        key.value = "";
        return update(() => api("PUT", keyPath, request));
      } }, "Guardar clave"),
      h("button", { type: "button", disabled: !settings.allow_network || !settings.has_key,
        onclick: () => update(() => api("DELETE", keyPath)) }, "Borrar clave"),
    );
  }

  function confirm(title, message, action) {
    const cancel = h("button", { type: "button", onclick: () => dialog.close() }, tr("Cancelar"));
    const accept = h("button", {
      class: "primary", type: "button", onclick: async () => {
        accept.disabled = true;
        try {
          await action();
          EL.forgetImages(); // las imágenes externas bloqueadas se vuelven a pedir
          if (S.report) renderCanvas();
          dialog.close();
          await refresh();
        } catch (error) {
          accept.disabled = false;
          toast(error.message, true);
        }
      },
    }, "Confirmar");
    const dialog = h("dialog", { id: "network-confirm", "aria-label": title },
      h("h2", {}, title), h("p", {}, message), h("div", { class: "md-f" }, cancel, accept));
    dialog.addEventListener("keydown", (event) => {
      if (event.key === "Escape") event.stopPropagation();
    });
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    cancel.focus();
  }

  function draw() {
    const pane = $(".opbox .op-r");
    if (!pane || !$(".opbox .op-c.on[data-c='Seguridad']")) return;
    let section = $("#network-settings", pane);
    if (!section) {
      section = h("section", { id: "network-settings" });
      pane.append(section);
    }
    if (!status) {
      section.textContent = tr("Ajuste de red no disponible.");
      return;
    }
    const toggle = h("input", {
      type: "checkbox", checked: status.allow_network, disabled: status.forced_off, id: "allow-network",
      onchange: async (event) => {
        const allow = event.target.checked;
        event.target.checked = status.allow_network;
        const save = () => api("POST", route, { allow_network: allow, confirmed: allow });
        if (allow) {
          confirm(tr("Permitir conexiones de red"),
            tr("Las consultas web y OData pueden enviar datos de tu equipo a los orígenes HTTPS que apruebes. Solo se autorizan para esta sesión."),
            save);
        } else {
          try {
            await save();
            await refresh();
            mapChanges?.postMessage("changed");
          } catch (error) {
            toast(error.message, true);
          }
        }
      },
    });
    section.replaceChildren(
      optionSwitch("Permitir conexiones de red", toggle),
      h("p", { id: "network-blocked", role: "status" }, tr("Intentos de red bloqueados: {0}", status.blocked_attempts)),
    );
    CustomVisual.options(section);
    drawMcp(section);
    drawMapSettings(section);
    if (status.forced_off) section.append(h("p", {}, tr("La red está deshabilitada por BINAM_NO_NETWORK.")));
    if (status.allow_network) drawCredentials(section);
    if (status.allow_network && status.pending_origins.length) {
      section.append(h("p", {}, tr("Orígenes pendientes de aprobación")),
        h("ul", {}, status.pending_origins.map((origin) => h("li", {},
          h("button", {
            type: "button",
            onclick: () => confirm(tr("Aprobar origen"),
              `¿Permitir que las consultas se conecten a ${origin.replace(/^interna:/, "")} durante esta sesión?` + (/^(tds:\/\/|odbc:|interna:)/.test(origin) ? tr(" Se permite también si el servidor está en este equipo o en la red interna.") : ""),
              // SQL Server suele estar en este equipo o en la red local; el diálogo lo dice.
              () => api("POST", route + "/origin", { origin: origin.replace(/^interna:/, ""), confirmed: true, confirmed_local: /^(tds:\/\/|odbc:|interna:)/.test(origin) })),
          }, origin.replace(/^interna:(.*)$/, "$1 (red interna)"))))));
    }
  }

  /* Credenciales de SQL Server: se guardan en el almacén de Windows (nunca en el proyecto ni en localStorage).
     El servidor solo devuelve origen y usuario; la contraseña no vuelve jamás al cliente. */
  async function drawCredentials(section) {
    $("#cred-settings", section)?.remove();
    const box = h("div", { id: "cred-settings" });
    section.append(box);
    let data;
    try { data = await api("GET", credRoute); } catch { return; }
    if (!box.isConnected) return;
    box.replaceChildren(h("p", {}, "Credenciales guardadas"));
    if (!data.credentials.length) {
      box.append(h("p", { class: "muted", id: "cred-empty" }, "Ninguna."));
      return;
    }
    box.append(h("ul", { id: "cred-list" }, data.credentials.map((c) => h("li", {},
      `${c.origin.replace(/^(tds:\/\/|apikey:)/, "")} · ${c.origin.startsWith("apikey:") ? tr("clave de API") : c.user} `,
      h("button", {
        type: "button", "data-origin": c.origin, onclick: async () => {
          try {
            await api("DELETE", credRoute, { server: c.origin });
            toast(tr("Credencial quitada"));
            drawCredentials(section);
          } catch (error) { toast(error.message, true); }
        },
      }, "Quitar")))));
  }

  let credDialog = null;
  function askCredentials(approved, web, challenge, apiKey) {
    if (credDialog) return;
    const server = h("input", { id: "cred-server", type: "text", size: 32, list: "cred-servers", autocomplete: "off", placeholder: web ? "https://servidor" : "servidor,1433" });
    const list = h("datalist", { id: "cred-servers" }, (approved || []).map((o) => h("option", { value: o.replace(/^tds:\/\//, "") })));
    if (web) { server.value = web; server.readOnly = true; }
    else if (approved && approved.length === 1) server.value = approved[0].replace(/^tds:\/\//, "");
    const user = h("input", { id: "cred-user", type: "text", autocomplete: "off" });
    const pass = h("input", { id: "cred-pass", type: "password", autocomplete: "off" });
    const msg = h("p", { id: "cred-msg", role: "status", class: "muted" });
    const close = () => { credDialog = null; dialog.remove(); };
    const save = h("button", {
      class: "primary", type: "button", id: "cred-save", onclick: async () => {
        const body = { server: server.value, user: user.value, password: pass.value, challenge };
        pass.value = ""; // la contraseña sale del DOM en cuanto se envía
        save.disabled = true;
        try {
          await api("PUT", credRoute, body);
          body.password = "";
          close();
          toast(tr("Credenciales guardadas. Vuelve a ejecutar la consulta."));
          await refresh();
        } catch (error) {
          body.password = "";
          save.disabled = false;
          msg.textContent = error.message;
          msg.style.color = "light-dark(#a4262c, var(--error-ink))";
        }
      },
    }, "Guardar");
    const dialog = h("dialog", { id: "cred-dialog", "aria-label": apiKey ? tr("Clave de API") : web ? "Credenciales web" : tr("Credenciales de SQL Server") },
      h("h2", {}, apiKey ? tr("Clave de API") : web ? tr("Credenciales web (Básica)") : tr("Credenciales de SQL Server")),
      h("p", {}, (apiKey ? tr("La consulta usa una clave de API. Se guarda") : web ? tr("El servidor pide usuario y contraseña. Se guardan") : tr("La consulta necesita iniciar sesión con usuario y contraseña de SQL. Se guardan"))
        + tr(" en el almacén de credenciales de Windows, no en el proyecto.")),
      h("label", { class: "op-row" }, "Servidor ", server), list,
      apiKey ? null : h("label", { class: "op-row" }, "Usuario ", user),
      h("label", { class: "op-row" }, apiKey ? "Clave " : "Contraseña ", pass), msg,
      h("div", { class: "md-f" }, h("button", { type: "button", onclick: close }, tr("Cancelar")), save));
    dialog.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.stopPropagation(); close(); } });
    credDialog = dialog;
    document.body.append(dialog);
    dialog.showModal();
    (apiKey ? pass : server.value ? user : server).focus();
  }

  // «Poner contraseña» de la actualización programada: aprueba el origen y abre el mismo cuadro
  window.pedirCredencialSql = async (origin) => {
    if (!await DLG.confirm(tr("¿Permitir que Binam Data se conecte a ") + origin.replace(/^tds:\/\//, "") + "?", { ok: "Permitir" })) return;
    await api("POST", "/api/settings/network/origin", { origin, confirmed: true, confirmed_local: true });
    askCredentials([origin]);
    document.getElementById("cred-server").value = origin.replace(/^tds:\/\//, "");
  };

  // Cualquier consulta que falle por falta de credenciales de Sql.Database abre el cuadro (el error se sigue propagando).
  const api0 = window.api;
  window.api = async function (method, url) {
    try {
      return await api0.apply(this, arguments);
    } catch (error) {
      if (/SQL Server credentials are required/.test(String(error && error.message)) && !credDialog) {
        api0("GET", credRoute).then((d) => askCredentials(d.approved), () => askCredentials([]));
      }
      // el destino sale del reto 401 que anotó el transporte, no del texto del error
      if (!credDialog && /Web credentials are required/.test(String(error && error.message))) {
        api0("GET", credRoute).then((d) => {
          const c = (d.challenges || []).at(-1);
          if (c) askCredentials([], c.origin, c.id, c.api_key);
        }, () => {});
      }
      throw error;
    }
  };

  // Options redraws its pane in place when the user selects a category.
  new MutationObserver(() => {
    const pane = $(".opbox .op-r");
    if (pane && !$("#network-settings", pane)) draw();
  }).observe(document.body, { childList: true, subtree: true });
  // Query evaluation can happen in several views and changes the server's counter.
  const poll = async () => {
    try {
      if (!document.hidden) await refresh();
    } catch { /* e.g. opened the page without the session token */ }
    setTimeout(poll, 3000);
  };
  poll();
})();
