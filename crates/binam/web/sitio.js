(() => {
  const endpoint = "/api/sitio/";
  const button = (text, action, attrs = {}) =>
    h("button", { type: "button", onclick: action, ...attrs }, tr(text));

  function dialog(title, body, buttons) {
    const heading = h("h2", {}, tr(title));
    const content = h("div", { class: "bd-main sitio-contenido" }, heading, body);
    const dlg = h("dialog", { class: "bd-dlg", "aria-label": tr(title) },
      h("div", { class: "bd-body" }, content),
      h("div", { class: "bd-foot sitio-botones" }, buttons, button("Cerrar", () => dlg.close())));
    dlg.addEventListener("keydown", event => event.stopPropagation());
    dlg.addEventListener("close", () => dlg.remove(), { once: true });
    document.body.append(dlg);
    dlg.showModal();
    return dlg;
  }

  function encode(bytes) {
    const chunks = [];
    for (let i = 0; i < bytes.length; i += 8192) {
      chunks.push(String.fromCharCode(...bytes.subarray(i, i + 8192)));
    }
    return btoa(chunks.join(""));
  }

  async function openSite() {
    const serial = S.serial;
    const confidential = ["Confidencial", "Altamente confidencial"].includes(S.report.sensitivity);
    const repo = h("input", { type: "text", maxlength: 100, spellcheck: false, id: "sitio-repo" });
    const consent = h("input", { type: "checkbox", id: "sitio-publico" });
    const extra = confidential ? h("input", { type: "checkbox", id: "sitio-confidencial" }) : null;
    const status = h("p", { role: "status" });
    const requirements = h("p");
    const result = h("div");
    const currentExpiry = h("p", { role: "status" });
    const expiry = h("select", { id: "sitio-caducidad" },
      Object.entries({
        "3600": "1 hora", "86400": "1 día", "604800": "7 días", "2592000": "30 días",
        custom: "Fecha y hora propias", none: "Sin límite",
      }).map(([value, label]) => h("option", { value }, tr(label))));
    expiry.value = "604800";
    const custom = h("input", { type: "datetime-local", id: "sitio-fecha" });
    const dateLabel = h("label", { for: custom.id }, tr("Fecha y hora de caducidad"));
    const deadline = () => {
      if (expiry.value === "none") return null;
      return expiry.value === "custom" ? Math.floor(new Date(custom.value).getTime() / 1000)
        : Math.floor(Date.now() / 1000) + Number(expiry.value);
    };
    const summary = h("div", {}, tr("Preparando el sitio…"));
    const password = CIFRADO.campos(() => update());
    const publicWarning = h("strong", {}, tr("Cualquiera en internet podrá descargar el sitio; los datos solo se ven con la contraseña."));
    const body = h("div", {},
      h("p", {}, publicWarning),
      h("p", {}, tr("Se publican cifrados los datos de todas las selecciones, también las filas de las tablas, en un repositorio público.")),
      h("p", {}, tr("Quien ya descargó los datos conserva su copia.")),
      h("p", {}, tr("GitHub puede conservar en el historial las versiones publicadas antes, aunque publiques de nuevo, caduque o dejes de publicar. Para borrarlas, elimina el repositorio en GitHub.")),
      password.nodo,
      h("label", { for: repo.id }, tr("Nombre del repositorio")), repo,
      h("p", {}, h("label", { for: expiry.id }, tr("Caducidad al publicar")), " ", expiry),
      h("p", {}, dateLabel, " ", custom),
      h("p", {}, tr("La hora de caducidad es aproximada. GitHub puede retrasar la retirada de los datos.")),
      currentExpiry,
      h("p", {}, h("label", {}, consent, " ", tr("Acepto publicar estos datos en internet."))),
      extra && h("p", {}, h("label", {}, extra, " ", tr("Confirmo que puedo publicar este informe marcado como confidencial."))),
      summary, requirements, status, result);
    let site, availability, retired = false, busy = true;
    const update = () => {
      const timed = expiry.value !== "none";
      const validDate = deadline() > Math.floor(Date.now() / 1000);
      expiry.disabled = busy || availability?.estado !== "ok";
      for (const option of expiry.options) option.disabled = option.value !== "none" && !availability?.workflow;
      custom.parentElement.hidden = expiry.value !== "custom";
      custom.disabled = expiry.disabled || !availability?.workflow;
      publish.disabled = busy || !site || !password.lista() || availability?.estado !== "ok" || !consent.checked
        || (extra && !extra.checked) || !/^[A-Za-z0-9][A-Za-z0-9_-]{0,99}$/.test(repo.value)
        || (timed && (!availability.workflow || !validDate));
      zip.disabled = busy || !site || !password.lista();
      stop.hidden = retired || !availability?.activo || availability.estado !== "ok";
      stop.disabled = busy;
    };
    const request = (values = {}) => ({ serial, ...values });
    const showExpiry = (date, active) => {
      currentExpiry.textContent = date
        ? tr("Caducidad de la publicación: {0}", new Date(date * 1000).toLocaleString(document.documentElement.lang || "es"))
        : active ? tr("Publicación sin límite de tiempo.") : "";
    };
    const showAvailability = (info) => {
      availability = info;
      showExpiry(info.caduca, info.activo);
      if (info.error) status.textContent = tr(info.error);
      if (info.retirado) status.textContent = tr("El informe caducó y se retiró el sitio.");
      if (info.repo) {
        repo.value = info.repo;
        repo.readOnly = true;
      }
    };
    const withinDialog = async (action) => {
      busy = true;
      status.textContent = "";
      update();
      try {
        await action();
      } catch (error) {
        status.textContent = tr(error.engineError || error.message);
      } finally {
        busy = false;
        update();
      }
    };
    /* los datos se cifran aquí, en el navegador: al servidor local solo llega el resultado */
    const seal = async () => {
      const files = await site.sellar(password.clave());
      let bytes = 0;
      const out = files.map(({ name, data }) => {
        const raw = new TextEncoder().encode(data);
        bytes += raw.byteLength;
        return { name, data: encode(raw) };
      });
      if (files.length > 256 || bytes > 24 * 1024 * 1024) throw new Error("El sitio contiene archivos inválidos o supera los límites.");
      return out;
    };
    const publish = button("Publicar", () => withinDialog(async () => {
      if (serial !== S.serial) throw new Error("El informe abierto cambió.");
      const caduca = deadline();
      if (expiry.value !== "none" && !(caduca > Math.floor(Date.now() / 1000))) {
        throw new Error("Elige una fecha y hora de caducidad futuras.");
      }
      if (typeof S.report.githubPages !== "string" || !/^[0-9a-f]{32}$/i.test(S.report.githubPages)) {
        S.report.githubPages = crypto.randomUUID().replaceAll("-", "");
        GDX.dirty.on = true;
      }
      const files = await seal();
      await api("PUT", "/api/report?serial=" + serial, JSON.stringify(S.report, REPORT_REPLACER));
      status.textContent = tr("Publicando en GitHub…");
      let published;
      try {
        published = await api("POST", endpoint + "publicar", request({
          repo: repo.value, publico: consent.checked, confidencial: extra?.checked || false, archivos: files, caduca,
        }));
      } finally {
        const info = await api("GET", endpoint + "estado").catch(() => null);
        if (info) showAvailability(info);
      }
      retired = false;
      showExpiry(published.caduca, true);
      const url = new URL(published.url);
      if (url.protocol !== "https:" || !url.hostname.endsWith(".github.io")) throw new Error("La dirección del sitio no es válida.");
      status.textContent = tr("GitHub puede tardar unos minutos en mostrar el sitio.")
        + (GDX.dirty.on ? " " + tr("Guarda el informe para conservar el vínculo de publicación.") : "");
      result.replaceChildren(h("p", {}, url.href), h("a", { href: url.href, target: "_blank", rel: "noopener noreferrer" }, tr("Abrir")));
    }), { class: "primary", id: "sitio-publicar" });
    const zip = button("Guardar sitio como ZIP", () => withinDialog(async () => {
      const response = await fetch(endpoint + "zip", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(request({ archivos: await seal() })),
      });
      if (!response.ok) {
        const error = await response.json().catch(() => ({}));
        throw new Error(error.error || "El sitio contiene archivos inválidos o supera los límites.");
      }
      const url = URL.createObjectURL(await response.blob());
      const link = h("a", { href: url, download: (availability?.repo || "informe") + ".zip" });
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    }));
    const stop = button("Dejar de publicar", () => withinDialog(async () => {
      const oauth = availability?.oauth;
      const cacheNotice = tr("GitHub puede seguir mostrando el sitio desde la caché durante unos 10 minutos. Quien ya descargó los datos conserva su copia.");
      const message = oauth
        ? "Se eliminará la rama publicada para desactivar el sitio."
        : "Se desactivará el sitio, se quitarán los datos de la rama publicada y el repositorio pasará a privado.";
      if (!await DLG.confirm(oauth ? tr(message) + " " + cacheNotice : tr(message), {
        ok: "Dejar de publicar", danger: true,
      })) return;
      await api("POST", endpoint + "retirar", request());
      retired = true;
      showExpiry(null, false);
      result.replaceChildren();
      status.textContent = oauth ? tr("Rama publicada eliminada.") + " " + cacheNotice : tr("Sitio desactivado.");
      status.textContent += " " + tr("GitHub puede conservar en el historial las versiones publicadas antes, aunque publiques de nuevo, caduque o dejes de publicar. Para borrarlas, elimina el repositorio en GitHub.");
    }));
    dialog("Sitio web (GitHub)", body, [zip, stop, publish]);
    for (const node of [repo, consent, extra, expiry, custom].filter(Boolean)) node.addEventListener("input", update);
    update();
    const [built, info] = await Promise.allSettled([
      Promise.resolve().then(() => VIVO.sitio({})), api("GET", endpoint + "estado"),
    ]);
    if (info.status === "fulfilled") {
      showAvailability(info.value);
      requirements.textContent = ({
        ok: info.value.workflow ? "" : tr("Para programar la caducidad, ejecuta gh auth refresh -s workflow y vuelve a abrir esta ventana."),
        gh: tr("Instala GitHub CLI desde {0} y ejecuta gh auth login.", "https://cli.github.com/"),
        sesion: info.value.oauth ? tr("Inicia sesión en GitHub desde la barra superior.")
          : tr("Inicia sesión con gh auth login en una terminal y vuelve a abrir esta ventana."),
        red: tr("Activa las conexiones de red en Configuración > Seguridad."),
      })[info.value.estado] || "";
    } else {
      status.textContent = tr("No se pudo comprobar la sesión de GitHub.");
    }
    try {
      if (built.status === "rejected") throw built.reason;
      if (built.value.bytes > 24 * 1024 * 1024) throw new Error("El sitio contiene archivos inválidos o supera los límites.");
      site = built.value;
      summary.replaceChildren(h("p", {}, tr("Tamaño del sitio: {0} MiB", nloc(site.bytes / 1024 ** 2, { maximumFractionDigits: 2 }))),
        site.avisos.length ? h("ul", {}, site.avisos.map(warning => h("li", {}, warning))) : null);
    } catch (error) {
      summary.textContent = tr(error.message || "No se pudo generar el sitio.");
    }
    busy = false;
    update();
  }

  ACT.publish = () => {
    const choose = (action) => () => { dlg.close(); action(); };
    const targets = [button("Carpeta compartida", choose(ACT.publicarEnCarpeta))];
    if (typeof VIVO !== "undefined" && typeof VIVO.sitio === "function") {
      targets.push(button("Sitio web (GitHub)", choose(openSite), { id: "publicar-sitio" }));
    }
    const dlg = dialog("Publicar", h("div", { class: "sitio-destinos" }, targets), []);
  };
})();
