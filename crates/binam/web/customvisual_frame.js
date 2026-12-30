"use strict";

function startVisualFrame(pkg) {
  const root = document.getElementById("visual");
  const sendToParent = parent.postMessage.bind(parent);
  const deny = (object, key) => {
    if (!object) return;
    try { Object.defineProperty(object, key, { value: undefined, configurable: false, writable: false }); } catch {}
  };
  for (const key of ["fetch", "XMLHttpRequest", "WebSocket", "EventSource", "RTCPeerConnection",
    "webkitRTCPeerConnection", "RTCDataChannel", "Worker", "SharedWorker", "importScripts", "open",
    "BroadcastChannel", "localStorage", "sessionStorage", "indexedDB"]) deny(window, key);
  deny(Navigator.prototype, "sendBeacon");
  deny(window.chrome?.webview, "postMessage");

  const emit = (type, value) => {
    const message = JSON.stringify({ ticket: pkg.ticket, type, value });
    if (message.length <= 32768) sendToParent(message, "*");
  };
  let visual, current, selection = [], selectedCallbacks = [];
  const hostOrigin = new URL(location.href).origin;
  const selectionId = (index) => Object.freeze({
    index, getKey: () => String(index), getSelector: () => ({ data: [] }),
    getSelectorsByColumn: () => ({}), hasIdentity: () => Number.isInteger(index),
    equals: (other) => other?.index === index, includes: (other) => other?.index === index,
  });
  const selectionManager = Object.freeze({
    hostServices: Object.freeze({ messageProxy: true, loadMoreData: () => false }),
    select: async (ids, multi) => {
      const next = (Array.isArray(ids) ? ids : [ids]).slice(0, 100).filter((id) => Number.isInteger(id?.index));
      selection = multi ? [...selection, ...next].slice(0, 100) : next;
      emit("select", selection.map((id) => id.index));
      return selection.slice();
    },
    clear: async () => { selection = []; emit("select", []); return []; },
    getSelectionIds: () => selection.slice(),
    hasSelection: () => selection.length > 0,
    registerOnSelectCallback: (fn) => { if (typeof fn === "function" && selectedCallbacks.length < 20) selectedCallbacks.push(fn); },
    showContextMenu: () => Promise.resolve(),
  });
  const tooltip = (value) => emit("tooltip", {
    coordinates: value?.coordinates?.slice(0, 2),
    items: value?.dataItems?.slice(0, 12).map((item) => ({
      name: String(item?.displayName ?? "").slice(0, 200), value: String(item?.value ?? "").slice(0, 300),
    })),
  });
  const colors = new Map();
  const palette = Object.freeze({
    get isHighContrast() { return false; },
    get foreground() { return { value: "#222222" }; },
    get background() { return { value: "#ffffff" }; },
    getColor: (key) => {
      if (!colors.has(key) && colors.size < 4096) colors.set(key, colors.size);
      const theme = current?.colors || ["#118dff"];
      return { value: theme[(colors.get(key) || 0) % theme.length] };
    },
  });
  const host = Object.freeze({
    locale: "es-ES",
    hostCapabilities: Object.freeze({ allowInteractions: true }),
    createSelectionIdBuilder: () => {
      let index;
      const builder = {
        withCategory: (_col, i) => { index = i; return builder; },
        withTable: (_table, i) => { index = i; return builder; },
        withSeries: () => builder, withMeasure: () => builder, withMatrixNode: () => builder,
        createSelectionId: () => selectionId(index),
      };
      return builder;
    },
    createSelectionManager: () => selectionManager,
    tooltipService: Object.freeze({ enabled: () => true, show: tooltip, move: tooltip, hide: () => emit("tooltip", null) }),
    colorPalette: palette,
    createLocalizationManager: () => Object.freeze({ getDisplayName: (key) => String(key) }),
    eventService: Object.freeze({ renderingStarted() {}, renderingFinished() {}, renderingFailed() {} }),
    launchUrl: (url) => { if (typeof url === "string") emit("link", url.slice(0, 2048)); },
    persistProperties: (changes) => emit("properties", changes),
    displayWarningIcon: (title) => emit("warning", String(title).slice(0, 200)),
    applyJsonFilter: (filter, _object, _property, action) => emit("filter", { filter, action }),
    formattingService: Object.freeze({ formatValue: (value, _format) => value == null ? "" : String(value) }),
  });

  const style = document.createElement("style");
  style.textContent = pkg.style;
  document.head.append(style);
  const powerbi = {
    VisualUpdateType: Object.freeze({ Data: 2, Resize: 4, ViewMode: 8, Style: 16, ResizeEnd: 32, All: 62 }),
    VisualDataChangeOperationKind: Object.freeze({ Create: 0, Append: 1, Segment: 2 }),
    visuals: { plugins: Object.create(null) },
    extensibility: { visualApiVersions: [] },
  };
  window.powerbi = powerbi;
  // API 1.x packages sometimes expect a few DOM and object helpers as frame globals.
  // Keep the compatibility adapter in this realm and give it no I/O or host references.
  const dollar = (element) => ({
    on: (events, handler) => {
      if (element instanceof Element && typeof handler === "function") {
        for (const type of String(events).split(/\s+/).slice(0, 16)) if (type) element.addEventListener(type, handler);
      }
    },
  });
  function extend(target, sources, deep, depth = 0) {
    if (!target || typeof target !== "object" || depth > 16) return target;
    for (const source of sources) {
      for (const [key, value] of Object.entries(source || {})) {
        if (["__proto__", "constructor", "prototype"].includes(key) || value === undefined) continue;
        if (deep && value && typeof value === "object") {
          const initial = Array.isArray(value) ? [] : {};
          target[key] = extend(initial, [target[key], value], true, depth + 1);
        } else target[key] = value;
      }
    }
    return target;
  }
  dollar.extend = (...args) => {
    const deep = typeof args[0] === "boolean" && args.shift();
    return extend(args.shift() || {}, args, deep);
  };
  function compare(left, right, partial, depth = 0) {
    if (Object.is(left, right)) return true;
    if (depth > 16 || !left || !right || typeof left !== "object" || typeof right !== "object") return false;
    const keys = Object.keys(right);
    return (partial || Object.keys(left).length === keys.length)
      && keys.every((key) => Object.hasOwn(left, key) && compare(left[key], right[key], partial, depth + 1));
  }
  window.$ = dollar;
  window._ = Object.freeze({
    isEqual: (left, right) => compare(left, right, false),
    isMatch: (left, right) => compare(left, right, true),
  });

  function accept(event) {
    if (event.source !== parent || event.origin !== hostOrigin || typeof event.data !== "string" || event.data.length > 1048576) return;
    let message;
    try { message = JSON.parse(event.data); } catch { return; }
    if (message?.ticket !== pkg.ticket || !["update", "selection", "destroy"].includes(message.type)) return;
    try {
      if (message.type === "destroy") {
        visual?.destroy?.();
        window.removeEventListener("message", accept);
        return;
      }
      if (message.type === "selection") {
        if (!Array.isArray(message.value) || message.value.length > 100 || !message.value.every(Number.isInteger)) return;
        selection = message.value.map(selectionId);
        for (const callback of selectedCallbacks) callback(selection.slice());
        return;
      }
      const value = message.value;
      if (!value?.viewport || !Array.isArray(value.dataViews) || !Array.isArray(value.colors) || !value.colors.length
        || ![value.viewport.width, value.viewport.height].every((n) => Number.isFinite(n) && n >= 0 && n <= 16384)) return;
      current = value;
      if (!visual) {
        const plugins = new Function("powerbi", "window", "document",
          pkg.script + "\n;return powerbi.visuals.plugins;")(powerbi, window, document);
        const plugin = plugins?.[pkg.guid];
        if (typeof plugin?.create !== "function") throw new Error(tr("No se encontró el complemento registrado para este GUID."));
        visual = plugin.create({ element: root, host });
      }
      for (const data of value.dataViews) {
        if (Array.isArray(data.categorical?.categories)) {
          for (const column of data.categorical.categories) {
            column.identity = column.values.map((_value, index) => selectionId(index));
          }
        }
        if (Array.isArray(data.table?.rows)) data.table.identity = data.table.rows.map((_row, index) => selectionId(index));
        const values = data.categorical?.values;
        if (Array.isArray(values)) {
          const series = data._series;
          let offset = 0;
          const grouped = series ? series.groups.map((group) => {
            const result = { name: group.name, values: values.slice(offset, offset + group.count) };
            offset += group.count;
            return result;
          }) : [{ values }];
          if (series) values.source = series.source;
          delete data._series;
          Object.defineProperty(values, "grouped", { value: () => grouped });
        }
      }
      visual.update({ dataViews: value.dataViews, viewport: value.viewport, type: value.type, operationKind: 0 });
      // The editor uses the declared properties. Calling the public methods lets the visual initialize
      // its formatting state without trusting returned UI definitions in the host.
      if (typeof visual.getFormattingModel === "function") visual.getFormattingModel();
      else for (const objectName of Object.keys(value.objects || {}).slice(0, 32)) visual.enumerateObjectInstances?.({ objectName });
      emit("rendered", null);
    } catch (error) {
      console.error(error);
      emit("error", String(error?.message || error).slice(0, 500));
    }
  }
  window.addEventListener("message", accept);
  window.addEventListener("pagehide", () => { try { visual?.destroy?.(); } catch {} }, { once: true });
  emit("ready", null);
}
