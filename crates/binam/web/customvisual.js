"use strict";

const CustomVisual = (() => {
  const maxPackage = 25 * 1024 * 1024;
  const maxReportPackages = 64 * 1024 * 1024;
  const approvalKey = (hash) => "binam.customVisual.import." + hash;
  const settingsRoute = "/api/customvisual/settings";
  const recovered = new WeakMap();

  function confirm(visual, execute = false) {
    return new Promise((resolve) => {
      const title = execute ? tr("Ejecutar un objeto visual") : tr("Importar un objeto visual");
      const cancel = h("button", { value: "cancel", autofocus: true }, tr("Cancelar"));
      const dialog = h("dialog", { "aria-label": title },
        h("form", { method: "dialog" },
          h("h2", {}, fileIcon("pbiviz", 24, true), " ", title),
          h("p", {}, visual.name + (visual.version ? " · " + visual.version : "")),
          h("p", {}, execute
            ? tr("Este código de terceros recibirá los datos de los campos del visual. Se ejecutará en un marco aislado sin acceso a los archivos ni a la API de Binam Data.")
            : tr("Este paquete contiene código de terceros. Binam Data guardará el archivo con el informe como recurso inactivo.")),
          h("p", {}, "SHA-256 " + visual.hash),
          cancel, h("button", { value: "accept" }, execute ? "Ejecutar" : "Importar")));
      dialog.addEventListener("close", () => {
        dialog.remove();
        resolve(dialog.returnValue === "accept");
      }, { once: true });
      document.body.append(dialog);
      dialog.showModal();
      cancel.focus();
    });
  }

  function options(section) {
    const toggle = h("input", { type: "checkbox", id: "allow-custom-visuals", disabled: true });
    section.append(optionSwitch("Permitir objetos visuales personalizados", toggle));
    api("GET", settingsRoute).then((settings) => {
      toggle.checked = settings?.allow === true;
      toggle.disabled = false;
    }).catch(() => {});
    toggle.addEventListener("change", async () => {
      const allow = toggle.checked;
      toggle.disabled = true;
      try {
        await api("PUT", settingsRoute, { allow, confirmed: true });
        renderCanvas();
      } catch (error) {
        toggle.checked = !allow;
        toast(error.message, true);
      } finally { toggle.disabled = false; }
    });
  }

  function packageOf(v) {
    return S.report?.meta?.customVisuals?.[v.customVisualHash] || v._customPackage;
  }
  function ensurePackage(v) {
    if (packageOf(v)) return Promise.resolve(packageOf(v));
    const report = S.report, guid = v.type.slice(7);
    let pending = recovered.get(report);
    if (!pending) { pending = new Map(); recovered.set(report, pending); }
    if (!pending.has(guid)) pending.set(guid, api("POST", "/api/customvisual/recover", { guid }));
    return pending.get(guid).then((pkg) => {
      v._customPackage = pkg;
      if (S.sel === v.id) renderViz();
      return pkg;
    });
  }
  const safeKey = (key) => typeof key === "string" && /^[a-z][\w-]{0,63}$/i.test(key);
  const roleDefs = (v) => {
    const roles = packageOf(v)?.capabilities?.dataRoles;
    return Array.isArray(roles) ? roles.slice(0, 32).filter((r) => safeKey(r?.name)) : [];
  };
  function wells(v) {
    const mappings = packageOf(v)?.capabilities?.dataViewMappings;
    const conditions = Array.isArray(mappings) ? mappings.slice(0, 16).flatMap((m) => Array.isArray(m?.conditions) ? m.conditions.slice(0, 16) : []) : [];
    return roleDefs(v).map((r) => {
      const limits = conditions.map((c) => c?.[r.name]?.max).filter((n) => Number.isInteger(n) && n >= 0);
      return ["cv_" + r.name, String(r.displayName || r.name).slice(0, 100),
        Math.min(16, limits.length ? Math.max(1, ...limits) : 8),
        r.kind === "Measure" || r.kind === 1 ? "val" : r.kind === "Grouping" || r.kind === 0 ? "col" : "any"];
    });
  }
  function accepts(v, key, field) {
    const role = roleDefs(v).find((r) => "cv_" + r.name === key);
    if (!Array.isArray(role?.requiredTypes) || !role.requiredTypes.length) return true;
    const type = field.kind === "measure" ? "number" : (tableOf(field.table)?.columns.find((c) => c.name === field.column)?.dtype || field.type || colType(field.table, field.column));
    const value = valueType(type);
    return role.requiredTypes.some((t) => t && Object.keys(value).some((key) => value[key] && t[key] === true));
  }
  function bindSaved(v) {
    const saved = v.pbi?.customContainer?.visual?.query?.queryState;
    for (const role of roleDefs(v)) {
      const key = "cv_" + role.name;
      const projections = saved?.[role.name]?.projections;
      if (Object.hasOwn(v.fields, key) || !Array.isArray(projections)) continue;
      v.fields[key] = projections.slice(0, 16).flatMap((p) => {
        const field = p?.field;
        if (typeof field?.Measure?.Property === "string") return [{ type: "measure", name: field.Measure.Property }];
        const col = field?.Column || field?.Aggregation?.Expression?.Column;
        if (typeof col?.Property !== "string" || typeof col?.Expression?.SourceRef?.Entity !== "string") return [];
        const table = col.Expression.SourceRef.Entity, column = col.Property;
        if (field.Aggregation) return [{ type: "agg", table, column, agg: ["SUM", "AVERAGE", "DISTINCTCOUNT", "MIN", "MAX", "COUNT", "MEDIAN", "STDEV", "VAR"][field.Aggregation.Function] || "SUM" }];
        return [{ table, column }];
      });
    }
    for (const s of format(v)) {
      const rows = v.pbi?.customContainer?.visual?.objects?.[s.id.slice(10)];
      const saved = Array.isArray(rows) ? rows.find((row) => row && !row.selector)?.properties : null;
      if (!saved) continue;
      const values = Object.fromEntries(s.props.flatMap((p) => {
        const value = pbiLiteral(saved[p.k]);
        return ["string", "boolean", "number"].includes(typeof value) ? [[p.k, value]] : [];
      }));
      v.format[s.id] = { ...values, ...v.format[s.id] };
    }
  }

  const primitives = (object) => object && typeof object === "object" && !Array.isArray(object) ? Object.entries(object).slice(0, 40) : [];
  function format(v) {
    return primitives(packageOf(v)?.capabilities?.objects).filter(([name]) => safeKey(name)).flatMap(([name, object]) => {
      const props = primitives(object?.properties).filter(([key]) => safeKey(key)).flatMap(([key, def]) => {
        const label = String(def?.displayName || key).slice(0, 100), t = def?.type;
        if (t?.fill) return [P.c(key, label, "#118dff")];
        if (t?.bool) return [P.b(key, label, false)];
        if (t?.numeric || t?.integer || t?.formatting?.fontSize) return [P.n(key, label, t.formatting?.fontSize ? 12 : 0, -1000000, 1000000)];
        if (t?.text || t?.formatting?.fontFamily) return [P.x(key, label, "")];
        if (Array.isArray(t?.enumeration)) {
          const items = t.enumeration.slice(0, 80).filter((x) => ["string", "number"].includes(typeof x?.value))
            .map((x) => [String(x.value).slice(0, 100), String(x.displayName || x.value).slice(0, 100)]);
          if (items.length) return [P.s(key, label, items[0][0], items)];
        }
        return [];
      });
      return props.length ? [sec("cv_object_" + name, String(object.displayName || name).slice(0, 100), props)] : [];
    });
  }
  function objects(v) {
    return Object.fromEntries(format(v).map((s) => [s.id.slice(10), Object.fromEntries(s.props.map((p) => {
      const value = v.format?.[s.id]?.[p.k] ?? p.d;
      return [p.k, p.t === "c" ? { solid: { color: value } } : value];
    }))]));
  }
  function saveObjects(v) {
    const values = objects(v);
    v.customObjects = Object.fromEntries(Object.entries(values).flatMap(([key, value]) => {
      const changed = v.format?.["cv_object_" + key];
      return changed ? [[key, Object.fromEntries(Object.entries(value).filter(([property]) => Object.hasOwn(changed, property)))]] : [];
    }));
  }
  function persist(v, changes) {
    const sections = format(v);
    for (const change of Array.isArray(changes?.merge) ? changes.merge.slice(0, 20) : []) {
      if (change?.selector != null || typeof change?.objectName !== "string") continue;
      const section = sections.find((s) => s.id === "cv_object_" + change.objectName);
      if (!section) continue;
      for (const [key, raw] of primitives(change.properties)) {
        const p = section.props.find((p) => p.k === key);
        if (!p) continue;
        const value = p.t === "c" ? raw?.solid?.color : raw;
        if ((p.t === "c" && typeof value === "string" && /^#[\da-f]{6}$/i.test(value))
          || (p.t === "b" && typeof value === "boolean") || (p.t === "n" && Number.isFinite(value))
          || (p.t === "x" && typeof value === "string" && value.length <= 2048)
          || (p.t === "s" && p.o.some(([k]) => k === value))) {
          v.format[section.id] = { ...v.format[section.id], [key]: value };
        }
      }
    }
    saveObjects(v);
    saveReport();
  }

  function valueType(type) {
    if (["int", "integer", "int64", "whole"].includes(type)) return { numeric: true, integer: true };
    if (["number", "double", "decimal", "currency", "percentage"].includes(type)) return { numeric: true };
    if (["datetime", "date", "dateTime", "time", "datetimezone"].includes(type)) return { dateTime: true };
    if (["boolean", "bool", "logical"].includes(type)) return { bool: true };
    return { text: true };
  }

  async function dataFor(v) {
    const roles = roleDefs(v);
    const bindings = roles.flatMap((r) => (v.fields["cv_" + r.name] || []).slice(0, 16).map((field) => ({ field, role: r.name }))).slice(0, 32);
    const group = bindings.filter(({ field }) => !field.type);
    const measure = bindings.filter(({ field }) => field.type);
    const order = group.concat(measure);
    const capabilities = packageOf(v)?.capabilities;
    const columns = order.map(({ field, role }, index) => ({
      displayName: field.alias || field.name || field.column,
      queryName: field.table ? field.table + "." + field.column : field.name,
      roles: { [role]: true }, index, isMeasure: index >= group.length,
      type: valueType(index >= group.length ? "number" : (tableOf(field.table)?.columns.find((c) => c.name === field.column)?.dtype || colType(field.table, field.column))),
    }));
    const result = order.length ? await api("POST", "/api/query", {
      groups: group.map(({ field }) => [field.table, field.column]), measures: specOf(measure.map(({ field }) => field)),
      filters: filtersFor(v), limit: Math.min(2000, Math.floor(12000 / order.length)),
    }) : { rows: [] };
    const rows = result.rows.map((row) => row.map((value) => typeof value === "string" ? value.slice(0, 1024) : value));
    const metadata = { columns, objects: objects(v) };
    const matches = (column, mapping) => {
      if (!mapping || typeof mapping !== "object") return false;
      if (column.roles[mapping.for?.in || mapping.bind?.to || mapping.in] === true) return true;
      if (Array.isArray(mapping.select)) return mapping.select.some((m) => matches(column, m));
      return false;
    };
    const mappings = Array.isArray(capabilities?.dataViewMappings) && capabilities.dataViewMappings.length
      ? capabilities.dataViewMappings.slice(0, 8) : [{ categorical: {}, table: {} }];
    const views = [];
    let selectionRows = null;
    for (const m of mappings) {
      if (!m || typeof m !== "object") continue;
      if (m.conditions?.length && Array.isArray(m.conditions) && !m.conditions.some((condition) =>
        Object.entries(condition || {}).every(([role, range]) => {
          const count = order.filter((c) => c.role === role).length;
          return count >= (range?.min ?? 0) && count <= (range?.max ?? Infinity);
        }))) continue;
      const view = { metadata };
      if (m.categorical) {
        const categories = columns.slice(0, group.length).filter((c) => !m.categorical.categories || matches(c, m.categorical.categories));
        const values = m.categorical.values ? columns.filter((c) => matches(c, m.categorical.values)
          || matches(c, m.categorical.values.group)) : columns.slice(group.length);
        const series = columns.slice(0, group.length).find((c) => c.roles[m.categorical.values?.group?.by]);
        if (series) {
          const categoryRows = new Map(), seriesRows = new Map();
          const keyOf = (row) => JSON.stringify(categories.map((c) => row[c.index]));
          for (const row of rows) {
            const key = keyOf(row), label = row[series.index];
            if (!categoryRows.has(key)) categoryRows.set(key, row);
            if (!seriesRows.has(label)) seriesRows.set(label, new Map());
            seriesRows.get(label).set(key, row);
          }
          const categoryList = Array.from(categoryRows.values());
          selectionRows ??= categoryList;
          const seriesValues = Array.from(seriesRows, ([name, cells]) => values.map((source) => ({
            source: { ...source, groupName: name },
            values: Array.from(categoryRows.keys(), (key) => cells.get(key)?.[source.index] ?? null),
          })));
          view.categorical = {
            categories: categories.map((source) => ({ source, values: categoryList.map((row) => row[source.index]) })),
            values: seriesValues.flat(),
          };
          view._series = { source: series, groups: Array.from(seriesRows.keys(), (name, i) => ({ name, count: seriesValues[i].length })) };
        } else {
          view.categorical = {
            categories: categories.map((source) => ({ source, values: rows.map((row) => row[source.index]) })),
            values: values.map((source) => ({ source, values: rows.map((row) => row[source.index]) })),
          };
        }
      }
      if (m.table) view.table = { columns, rows };
      if (m.single) {
        const col = columns.find((c) => matches(c, m.single)) || columns.at(-1);
        view.single = { value: rows[0]?.[col?.index] ?? null };
      }
      if (m.matrix || m.tree) {
        const groups = columns.slice(0, group.length);
        const across = groups.filter((c) => matches(c, m.matrix?.columns));
        const axis = groups.filter((c) => !across.includes(c));
        const measures = columns.slice(group.length);
        const root = { children: [] };
        const columnRoot = { children: [] };
        const levels = axis.map((source) => ({ sources: [source] }));
        const columnSlots = new Map();
        const getNode = (parent, fields, row) => {
          for (const [level, col] of fields.entries()) {
            let child = parent.children.find((c) => c.value === row[col.index]);
            if (!child) { child = { value: row[col.index], level, children: [] }; parent.children.push(child); }
            parent = child;
          }
          return parent;
        };
        for (const row of rows) {
          const node = getNode(root, axis, row);
          const key = JSON.stringify(across.map((c) => row[c.index]));
          if (!columnSlots.has(key)) { columnSlots.set(key, columnSlots.size); getNode(columnRoot, across, row); }
          node.values ??= {};
          for (const [i, c] of measures.entries()) node.values[columnSlots.get(key) * measures.length + i] = { value: row[c.index], valueSourceIndex: i };
        }
        if (m.matrix) view.matrix = {
          rows: { root, levels }, columns: { root: columnRoot, levels: across.map((source) => ({ sources: [source] })) }, valueSources: measures,
        };
        if (m.tree) view.tree = { root };
      }
      views.push(view);
    }
    return { rows: selectionRows || rows, views, group, objects: metadata.objects };
  }

  const controllers = new WeakMap();
  async function draw(v, body, epoch) {
    controllers.get(body)?.abort();
    const controller = new AbortController();
    controllers.set(body, controller);
    const { signal } = controller;
    const live = () => !signal.aborted && body.isConnected && S.tick === epoch;
    const message = (text, action) => {
      if (live()) body.replaceChildren(h("p", { class: "muted" }, text), ...(action ? [action] : []));
    };
    try {
      const pkg = await ensurePackage(v);
      if (!live()) return;
      bindSaved(v);
      if (S.sel === v.id && v._customPackage) renderViz();
      const settings = await api("GET", settingsRoute);
      if (settings?.allow !== true) {
        message("Objeto visual personalizado inactivo.", h("button", { onclick: () => ACT.options("Seguridad") }, "Abrir Opciones"));
        return;
      }
      const mount = async () => {
        if (!live()) return;
        const result = await dataFor(v);
        if (!live()) return;
        const raw = atob(pkg.package);
        const bytes = Uint8Array.from(raw, (c) => c.charCodeAt(0));
        const response = await fetch("/api/customvisual/prepare", { method: "POST", body: bytes, signal });
        const prepared = await response.json();
        if (!response.ok) throw new Error(prepared.error || tr("No se pudo preparar el marco."));
        if (!live()) return;
        const expected = "/cv/" + pkg.hash + "/frame.html?ticket=" + prepared.ticket;
        if (prepared.src !== expected || !/^[\da-f]{48}$/.test(prepared.ticket)) throw new Error(tr("Marco inválido."));
        const frame = h("iframe", { sandbox: "allow-scripts", referrerpolicy: "no-referrer",
          title: pkg.name, style: "width:100%;height:100%;border:0;display:block" });
        const tip = h("div", { hidden: true, role: "tooltip", style: "position:absolute;top:12px;left:12px;z-index:4;padding:6px;background:var(--surface,#fff);box-shadow:0 1px 6px #888;pointer-events:none" });
        const deadline = setTimeout(() => { message(tr("El objeto visual no respondió en 10 segundos.")); controller.abort(); }, 10000);
        const monitor = setInterval(() => { if (!live() || !frame.isConnected) controller.abort(); }, 250);
        signal.addEventListener("abort", () => { clearInterval(monitor); clearTimeout(deadline); frame.remove(); }, { once: true });
        let ready = false;
        let rendered = false;
        let requests = 0;
        const send = (type, value) => {
          const payload = JSON.stringify({ ticket: prepared.ticket, type, value });
          if (payload.length > 1048576) throw new Error(tr("El resultado excede el límite del marco."));
          frame.contentWindow.postMessage(payload, "*");
        };
        const group = result.group[0]?.field;
        const select = (indices) => {
          if (!group || !Array.isArray(indices) || indices.length > 100
            || !indices.every((n) => Number.isInteger(n) && n >= 0 && n < result.rows.length)) return;
          S.cross = indices.length ? { vid: v.id, page: S.page, table: group.table, column: group.column,
            values: Array.from(new Set(indices.map((n) => result.rows[n][0]))) } : null;
          S.sel = v.id;
          refreshOthers();
          renderViz();
        };
        window.addEventListener("message", (event) => {
          if (!live() || event.source !== frame.contentWindow || event.origin !== "null"
            || typeof event.data !== "string" || event.data.length > 32768 || ++requests > 2048) return;
          let m;
          try { m = JSON.parse(event.data); } catch { return; }
          if (m?.ticket !== prepared.ticket) return;
          if (m.type === "ready" && !ready && m.value === null) {
            ready = true;
            try {
              send("update", { dataViews: result.views, colors: Array.from({ length: 10 }, (_, i) => color(v, i)),
                viewport: { width: frame.clientWidth, height: frame.clientHeight }, objects: result.objects, type: 2 | 4 });
              if (group && S.cross?.vid === v.id) send("selection", result.rows.flatMap((row, i) => S.cross.values.includes(row[0]) ? [i] : []).slice(0, 100));
            } catch (error) { message(error.message); controller.abort(); }
          } else if (m.type === "rendered" && ready && m.value === null) {
            rendered = true;
            clearTimeout(deadline);
            frame.dataset.rendered = "true";
          } else if (m.type === "error" && ready && typeof m.value === "string") {
            message(m.value.slice(0, 500));
            controller.abort();
          } else if (m.type === "select" && rendered) select(m.value);
          else if (m.type === "properties" && ready) persist(v, m.value);
          else if (m.type === "tooltip" && ready) {
            tip.hidden = !Array.isArray(m.value?.items);
            tip.replaceChildren(...(tip.hidden ? [] : m.value.items.slice(0, 12).filter((x) => typeof x?.name === "string" && typeof x?.value === "string")
              .map((x) => h("div", {}, x.name.slice(0, 200) + " " + x.value.slice(0, 300)))));
            const coords = m.value?.coordinates;
            if (Array.isArray(coords) && coords.length === 2 && coords.every(Number.isFinite)) {
              tip.style.left = Math.max(0, Math.min(coords[0] + 8, frame.clientWidth - tip.offsetWidth)) + "px";
              tip.style.top = Math.max(0, Math.min(coords[1] + 8, frame.clientHeight - tip.offsetHeight)) + "px";
            }
          } else if (m.type === "link" && rendered && typeof m.value === "string" && m.value.length <= 2048) {
            let url;
            try { url = new URL(m.value); } catch { return; }
            if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) return;
            const button = h("button", { onclick: async () => {
              if (await DLG.confirm(tr("¿Abrir este vínculo en el navegador?\n") + url.href, { ok: "Abrir" })) window.open(url.href, "_blank", "noopener,noreferrer");
              button.remove();
            } }, tr("Abrir vínculo"));
            tip.replaceChildren(button);
            tip.hidden = false;
          } else if (m.type === "warning" && ready && typeof m.value === "string") {
            frame.title = pkg.name + " · " + m.value.slice(0, 200);
          } else if (m.type === "filter" && rendered && group) {
            const filter = m.value?.filter, target = filter?.target;
            if (filter == null || m.value.action === 1) select([]);
            else if (target?.table === group.table && target?.column === group.column
              && filter.operator === "In" && Array.isArray(filter.values) && filter.values.length <= 100)
              select(result.rows.flatMap((row, i) => filter.values.includes(row[0]) ? [i] : []).slice(0, 100));
          }
        }, { signal });
        frame.src = expected;
        body.replaceChildren(frame, tip);
      };
      if (settings?.approved?.[pkg.hash] === true) await mount();
      else {
        const button = h("button", { onclick: async () => {
          button.disabled = true;
          try {
            if (!(await confirm(pkg, true)) || !live()) return;
            await api("PUT", settingsRoute, { approve: pkg.hash, confirmed: true });
            await mount();
          } catch (error) { message(error.message); }
          finally { button.disabled = false; }
        } }, "Habilitar este visual");
        message(tr("Confirma la ejecución del código de terceros."), button);
      }
    } catch (error) {
      message(error.message);
    }
  }

  async function importFile(file) {
    const report = S.report;
    if (!report) throw new Error(tr("Abre un informe antes de importar un visual."));
    if (file.size > maxPackage) throw new Error(tr("El paquete supera los 25 MiB."));
    const response = await fetch("/api/customvisual/inspect", {
      method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file,
    });
    const visual = await response.json().catch(() => null);
    if (!response.ok) throw new Error(visual?.error || tr("No se pudo validar el paquete."));
    let approved = false;
    try { approved = localStorage.getItem(approvalKey(visual.hash)) === "1"; } catch {}
    if (!approved && !(await confirm(visual))) return;
    const data = await new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result.split(",", 2)[1]);
      reader.onerror = () => reject(new Error(tr("No se pudo leer el paquete.")));
      reader.readAsDataURL(file);
    });
    if (report !== S.report) throw new Error(tr("El informe cambió durante la importación."));
    const packages = report.meta?.customVisuals || {};
    if (Object.hasOwn(packages, visual.hash)) return toast(tr("El paquete ya está en el informe."));
    const total = Object.values(packages).reduce((sum, pack) => sum + (pack?.package?.length || 0), data.length);
    if (total > Math.ceil(maxReportPackages / 3) * 4) {
      throw new Error(tr("Se alcanzó el límite de paquetes del informe."));
    }
    report.meta = { ...report.meta, customVisuals: { ...packages, [visual.hash]: { ...visual, package: data } } };
    try { localStorage.setItem(approvalKey(visual.hash), "1"); } catch {}
    saveReport();
    renderViz();
    toast(tr("Objeto visual importado como recurso inactivo."));
  }

  function pick() {
    const input = h("input", { type: "file", accept: ".pbiviz", id: "file-pbiviz", hidden: true });
    input.addEventListener("cancel", () => input.remove(), { once: true });
    input.addEventListener("change", () => {
      const file = input.files[0];
      input.remove();
      if (file) importFile(file).catch((error) => ACT.notice(tr("Importar un objeto visual"), error.message));
    }, { once: true });
    document.body.append(input);
    input.click();
  }

  async function appSource(status) {
    try {
      const settings = await api("GET", "/api/settings/network");
      status.textContent = settings.allow_network
        ? tr("El catálogo de AppSource todavía no está disponible.")
        : tr("Activa la red en Opciones.");
    } catch {
      status.textContent = tr("No se pudo consultar la configuración de red.");
    }
  }

  function buttons() {
    return Object.entries(S.report?.meta?.customVisuals || {}).flatMap(([hash, visual]) => {
      if (!/^[0-9a-f]{64}$/.test(hash) || typeof visual?.name !== "string"
        || typeof visual.guid !== "string" || !/^[a-z\d_-]{1,128}$/i.test(visual.guid)) return [];
      const type = "custom:" + visual.guid;
      return [h("button", {
        class: "vi", title: visual.name, "aria-label": visual.name, "data-type": type,
        onclick: () => addVisual(type, false, { hash, name: visual.name }),
      }, typeof visual.icon === "string" && /^data:image\/png;base64,[A-Za-z0-9+/=]{12,131072}$/.test(visual.icon)
        ? h("img", { src: visual.icon, width: 22, height: 22, alt: "" }) : ico("table", 24))];
    });
  }

  return { pick, appSource, buttons, options, wells, accepts, format, saveObjects, draw };
})();
