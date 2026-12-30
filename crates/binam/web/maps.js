"use strict";
/* Binam Data maps and "analytic" visuals: Map / Filled map / Shape map / Azure map on an offline basemap (geo.js, Natural Earth, public domain),
   Key influencers, Decomposition tree, Smart narrative, Q&A, Goals (scorecard), placeholders for visuals that need external runtimes,
   and the "Obtener más objetos visuales" dialog. Loaded after viz.js and geo.js; uses the helpers of charts.js / viz.js. */

(() => {
  const css = `
.mapbox{position:relative;width:100%;height:100%;overflow:hidden;border-radius:2px;user-select:none}
.mapbox svg{display:block;cursor:grab}.mapbox svg:active{cursor:grabbing}
.mapbox .mctl{position:absolute;right:8px;top:8px;display:flex;flex-direction:column;gap:2px}
.mapbox .mctl button{width:26px;height:26px;border:1px solid #c8c6c4;background:#fff;color:#323130;font-size:15px;line-height:1;cursor:pointer;padding:0}
.mapbox .mctl button:hover{background:#f3f2f1}
.mapbox .maplegend{position:absolute;left:8px;bottom:8px;background:rgba(255,255,255,.88);padding:4px 8px;border-radius:2px;font-size:11px;color:#323130;max-width:60%}
.mapbox .maplegend .grad{height:8px;width:120px;margin:2px 0;border:1px solid #d2d0ce}
.mapbox .maplegend .gl{display:flex;justify-content:space-between}
.mapbox .mapnote{position:absolute;left:8px;top:6px;font-size:10.5px;color:#a4262c;background:rgba(255,255,255,.85);padding:1px 5px}
.mapbox .mapattr{position:absolute;right:6px;bottom:3px;font-size:9px;color:#605e5c;background:rgba(255,255,255,.6);padding:0 3px}
.smgrid{display:grid;gap:6px}.smp{display:flex;flex-direction:column;min-width:0;min-height:0;border:1px solid #edebe9;border-radius:2px}
.smt{text-align:center;color:#605e5c;font-weight:600;padding:2px 0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.smc{flex:1;min-height:0;min-width:0}.smfluent .smp{border:0;border-radius:0}.smfluent .smp+.smp{border-left:1px solid #edebe9}.smfluent .smt{text-align:left;color:var(--ink);padding-left:8px}
.zoomsl{position:absolute;left:12px;right:12px;bottom:2px;height:18px;--zc:#2f80ed}.zoomsl .zt{position:absolute;left:0;right:0;top:8px;height:3px;background:#d2d0ce;border-radius:2px}
.zoomsl input{position:absolute;left:0;width:100%;top:0;margin:0;height:18px;background:none;pointer-events:none;-webkit-appearance:none;appearance:none;accent-color:var(--zc)}
.zoomsl input::-webkit-slider-thumb{pointer-events:auto;cursor:ew-resize}.zoomsl input::-moz-range-thumb{pointer-events:auto;cursor:ew-resize}
.sl-items.hz{display:flex;flex-wrap:wrap;gap:4px 14px}.sl-q,.sl-in{width:100%;box-sizing:border-box;margin-bottom:4px;padding:3px 6px;border:1px solid #c8c6c4}
.kinf,.dtree,.smart,.qav,.goalsv,.phv{height:100%;box-sizing:border-box;overflow:auto;font-size:12px;color:#252423}
.kinf{display:flex;gap:10px}.kinf .kl{flex:1 1 45%;min-width:0}.kinf .kr{flex:1 1 55%;min-width:0}.kinf h4,.dtree h4{margin:0 0 4px;font-size:12px;color:#605e5c;font-weight:600}
.kinf .ki{display:flex;align-items:center;gap:6px;padding:4px 6px;border:1px solid #edebe9;border-radius:3px;margin-bottom:3px;cursor:pointer;background:#fff}
.kinf .ki.on{border-color:#2f80ed;background:#eff6fc}.kinf .ki b{margin-left:auto;white-space:nowrap}.kinf .ki .ar{font-weight:700}
.dtree{display:flex;gap:26px;padding:6px;align-items:flex-start}.dtree .dcol{min-width:150px;display:flex;flex-direction:column;gap:5px}
.dtree .dn{position:relative;border:1px solid #d2d0ce;border-radius:3px;padding:4px 8px 8px;background:#fff;cursor:pointer;overflow:hidden}
.dtree .dn.on{border-color:#f2c811;box-shadow:0 0 0 1px #f2c811}.dtree .dn i{position:absolute;left:0;bottom:0;height:4px}
.dtree .dn small{display:block;color:#605e5c}.dtree .dn b{display:block}.dtree select{font-size:11px;max-width:150px}
.dtree .dcol+.dcol:before{content:"";}
.smart{padding:8px 10px;line-height:1.5}.smart p{margin:0 0 8px}.qav{padding:6px;display:flex;flex-direction:column;gap:6px}.qav input.qi{width:100%;box-sizing:border-box;padding:6px 8px;border:1px solid #8a8886;border-radius:3px}
.qav .qs{display:flex;flex-wrap:wrap;gap:4px}.qav .qs button{border:1px solid #c8c6c4;background:#faf9f8;border-radius:12px;padding:2px 9px;cursor:pointer;font-size:11px}
.qav .qa-a{font-size:15px}.qav .qb{display:grid;grid-template-columns:minmax(60px,30%) 1fr auto;gap:3px 6px;align-items:center}.qav .qb i{display:block;height:10px;background:#2f80ed}
.goalsv table{width:100%;border-collapse:collapse}.goalsv th{text-align:left;color:#605e5c;font-weight:600;padding:4px 6px;border-bottom:1px solid #d2d0ce}.goalsv td{padding:5px 6px;border-bottom:1px solid #edebe9}
.goalsv .st{display:inline-block;padding:1px 8px;border-radius:10px;color:#fff;font-size:11px}.goalsv .pb{height:6px;background:#e1dfdd;border-radius:3px;min-width:60px}.goalsv .pb i{display:block;height:100%;border-radius:3px}
.phv{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px;text-align:center;padding:12px;background:#faf9f8}.phv h3{margin:0;font-size:14px}.phv p{margin:0;max-width:520px;color:#605e5c}.phv .fl{font-size:11px;color:#605e5c}
.phv textarea{width:90%;max-width:520px;height:70px;font-family:Consolas,monospace;font-size:11px;resize:none;background:#fff;color:#605e5c}
.mvback{position:fixed;inset:0;background:rgba(0,0,0,.4);z-index:9999;display:flex;align-items:center;justify-content:center}
.mvdlg{background:var(--panel);width:min(760px,92vw);max-height:80vh;display:flex;flex-direction:column;border-radius:4px;box-shadow:0 8px 32px rgba(0,0,0,.35);font-size:13px}
.mvdlg header{padding:12px 16px;border-bottom:1px solid #e1dfdd;display:flex;align-items:center;gap:8px}.mvdlg header h2{margin:0;font-size:16px;flex:1}
.mvdlg .mvb{padding:10px 16px;overflow:auto}.mvdlg .mvg{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:8px}
.mvdlg .mvc{border:1px solid #e1dfdd;border-radius:3px;padding:8px;display:flex;gap:8px;align-items:center}.mvdlg .mvc button{margin-left:auto}
.mvdlg .mvn{background:light-dark(#fff4ce,var(--warning-bg));padding:6px 10px;margin-bottom:8px;border-radius:3px}`;
  const st = document.createElement("style");
  st.textContent = css;
  document.head.append(st);
})();

/* ---------- geography ---------- */
const GEOI = (() => {
  const nz = (s) => String(s ?? "").normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();
  const mk = () => new Map(), C = mk(), R = mk(), CI = mk();
  const put = (m, k, x) => { k = nz(k); if (k && k !== "-99" && !m.has(k)) m.set(k, x); };
  GEO.countries.forEach((c) => { if (c.a3 === "ATA") return; c.kind = "country"; [c.n, c.en, c.a2, c.a3].forEach((k) => put(C, k, c)); });
  const alias = { "estados unidos": "USA", "ee.uu.": "USA", "eeuu": "USA", "ee uu": "USA", "usa": "USA", "us": "USA", "reino unido": "GBR", "uk": "GBR", "espana": "ESP", "mexico": "MEX", "alemania": "DEU", "francia": "FRA", "italia": "ITA", "brasil": "BRA", "japon": "JPN", "china": "CHN", "rusia": "RUS", "peru": "PER", "panama": "PAN", "canada": "CAN", "holanda": "NLD", "paises bajos": "NLD", "corea del sur": "KOR" };
  for (const [k, a3] of Object.entries(alias)) { const c = GEO.countries.find((x) => x.a3 === a3); if (c) put(C, k, c); }
  GEO.regions.forEach((c) => { c.kind = "region"; [c.n, c.es, c.pc, "us-" + c.pc].forEach((k) => put(R, k, c)); });
  GEO.cities.forEach(([n, alt, lat, lon]) => { const c = { kind: "city", n, c: [lon, lat] }; put(CI, n, c); String(alt).split("|").forEach((a) => put(CI, a, c)); });
  return { nz, C, R, CI };
})();
/* name -> { kind, n, c:[lon,lat], r? } following the order each map type prefers */
function geoResolve(name, order) {
  const k = GEOI.nz(name);
  for (const o of order) { const hit = (o === "city" ? GEOI.CI : o === "region" ? GEOI.R : GEOI.C).get(k); if (hit) return hit; }
  return null;
}
const mercY = (lat) => Math.log(Math.tan(Math.PI / 4 + (Math.max(-80, Math.min(84, lat)) * Math.PI) / 360));

function tilesFor({ left, top, span }, [width, height], tileSize) {
  const zoom = Math.min(19, Math.max(0, Math.round(Math.log2(span / tileSize))));
  for (let z = zoom; z >= 0; z--) {
    const n = 2 ** z, size = span / n;
    const x0 = Math.floor(-left / size), x1 = Math.ceil((width - left) / size);
    const y0 = Math.max(0, Math.floor(-top / size)), y1 = Math.min(n, Math.ceil((height - top) / size));
    if (y1 <= y0 || x1 <= x0) return null;
    if ((x1 - x0) * (y1 - y0) > 48) continue;
    const tiles = [], positions = [], indices = new Map();
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
      const column = ((x % n) + n) % n, key = `${column}/${y}`;
      if (!indices.has(key)) {
        indices.set(key, tiles.length);
        tiles.push([column, y]);
      }
      positions.push({ index: indices.get(key), x: left + x * size, y: top + y * size, size });
    }
    return { z, tiles, positions };
  }
  return null;
}

const MAP_PROVIDERS = {
  arcgis: { name: "ArcGIS", tileSize: 512, limit: "1.500.000" },
  azure: { name: "Azure Maps", tileSize: 256, limit: "60.000" },
};

const LiveMaps = (() => {
  const pending = new WeakMap(), printFallbacks = new WeakMap();
  let settings, reading, blocked, queue = Promise.resolve();

  async function refresh(force = false) {
    if (!reading) reading = api("GET", "/api/maps/settings")
      .catch(() => ({ state: "sin_conexion" }))
      .finally(() => { reading = null; });
    const next = await reading;
    if (force || JSON.stringify(next) !== JSON.stringify(settings)) {
      settings = next;
      blocked = null;
    }
    return settings;
  }

  async function wait(root, timeout) {
    const jobs = [...root.querySelectorAll(".mapbox")].map((box) => pending.get(box)).filter(Boolean);
    if (!jobs.length) return;
    let timer;
    await Promise.race([Promise.allSettled(jobs), new Promise((resolve) => { timer = setTimeout(resolve, timeout); })]);
    clearTimeout(timer);
  }

  function track(box, update) {
    const previous = pending.get(box);
    previous?.cancelDelay();
    let cancelDelay;
    const task = new Promise((resolve) => {
      const timer = setTimeout(() => resolve(update()), 250);
      cancelDelay = () => { clearTimeout(timer); resolve(); };
    });
    task.cancelDelay = cancelDelay;
    pending.set(box, task);
    task.finally(() => { if (pending.get(box) === task) pending.delete(box); }).catch(() => {});
  }

  function fetchBatch(currentSettings, valid, batch) {
    const job = queue.then(async () => {
      const deadline = performance.now() + 21_000;
      while (valid() && currentSettings === settings) {
        if (blocked) return { state: blocked };
        const response = await api("POST", "/api/maps/tiles", batch);
        if (currentSettings !== settings) return;
        if (["clave_rechazada", "cuota"].includes(response.state)) blocked = response.state;
        if (response.state !== "ocupado" || performance.now() >= deadline) return response;
        await new Promise((resolve) => setTimeout(resolve, 500));
      }
    });
    queue = job.catch(() => {});
    return job;
  }

  function preparePrint(source, clone) {
    const originals = source.querySelectorAll(".mapbox");
    clone.querySelectorAll(".mapbox").forEach((box, index) => {
      const fallback = printFallbacks.get(originals[index]);
      const raster = box.querySelector(".maptiles");
      const attr = box.querySelector(".mapattr");
      if (fallback && raster && /zenrin/i.test(attr.textContent)) {
        raster.replaceWith(fallback.world.cloneNode(true));
        attr.textContent = fallback.text;
        attr.style.cssText = "";
      }
    });
  }

  return { refresh, wait, track, fetchBatch, preparePrint, printFallbacks, settings: () => settings || refresh() };
})();

function connectMapLayer(box, world, attr, view, width, height, style, visualType) {
  const offline = attr.textContent, raster = svg("g", { class: "maptiles", "pointer-events": "none" });
  const connect = h("button", {
    class: "map-connect", type: "button", hidden: true,
    style: "position:absolute;left:8px;bottom:20px",
    onclick: () => window.approveMapProvider(connect.dataset.provider),
  }, "Conectar mapa");
  box.append(connect);
  let revision = 0;

  return () => {
    const current = ++revision;
    if (raster.parentNode) raster.replaceWith(world);
    raster.replaceChildren();
    attr.textContent = offline;
    attr.style.cssText = "";
    connect.hidden = true;
    LiveMaps.printFallbacks.delete(box);
    const valid = () => current === revision && box.isConnected;
    let providerName;
    const showFailure = (state) => {
      const messages = {
        clave_rechazada: providerName + tr(" rechazó la clave."),
        cuota: tr("Se alcanzó el límite mensual de teselas."),
        fallo: tr("No se pudo cargar el mapa de {0}.", providerName),
        ocupado: tr("El mapa de ") + providerName + " sigue ocupado.",
      };
      if (valid() && providerName) attr.textContent = offline + " · " + (messages[state] || messages.fallo);
    };
    LiveMaps.track(box, async () => {
      try {
        const settings = await LiveMaps.settings();
        if (!valid()) return;
        const provider = MAP_PROVIDERS[settings.provider];
        if (!provider || (visualType === "arcgis" && settings.provider !== "arcgis")) return;
        providerName = provider.name;
        connect.dataset.provider = settings.provider;
        connect.hidden = settings.state !== "sin_aprobar";
        if (settings.state !== "ok") return;
        const batch = tilesFor(view(), [width, height], provider.tileSize);
        if (!batch) return;
        const tileStyle = settings.provider === "azure"
          ? (style === "aerial" && batch.z > 0 ? "aerial" : style === "dark" ? "dark" : "navigation")
          : (["light", "gray"].includes(style) ? "light-gray" : "navigation");
        const response = await LiveMaps.fetchBatch(settings, valid, {
          provider: settings.provider, style: tileStyle, z: batch.z, tiles: batch.tiles,
        });
        if (!valid() || !response) return;
        if (response.state !== "ok" || !response.attribution?.trim()
            || response.tiles?.length !== batch.tiles.length
            || !response.tiles.every((uri) => /^data:image\/(png|jpeg);base64,[A-Za-z0-9+/]+=*$/.test(uri))) {
          showFailure(response.state);
          return;
        }
        await Promise.all(response.tiles.map(async (uri) => {
          const image = new Image();
          image.src = uri;
          await image.decode();
        }));
        if (!valid()) return;
        const azure = settings.provider === "azure";
        attr.textContent = azure
          ? response.attribution + " · Microsoft product screen shot(s) reprinted with permission from Microsoft Corporation."
          : response.attribution;
        attr.style.cssText = "position:absolute;right:6px;bottom:3px;padding:0 3px;font-size:12px;line-height:1.2;color:#282828;background:#fff;z-index:2;max-width:calc(100% - 12px);overflow-wrap:anywhere;pointer-events:none";
        if (attr.offsetHeight + 6 > box.clientHeight) {
          attr.textContent = offline;
          attr.style.cssText = "";
          return;
        }
        raster.replaceChildren(...batch.positions.map(({ index, x, y, size }) =>
          svg("image", { href: response.tiles[index], x, y, width: size, height: size, preserveAspectRatio: "none" })));
        world.replaceWith(raster);
        if (azure) LiveMaps.printFallbacks.set(box, { world, text: offline });
      } catch {
        showFailure("fallo");
      }
    });
  };
}
const hexN = (h_) => { const n = parseInt(String(h_).replace("#", ""), 16); return [n >> 16, (n >> 8) & 255, n & 255]; };
const lerpC = (a, b, t) => { const A = hexN(a), B = hexN(b); return "#" + A.map((x, i) => Math.round(x + (B[i] - x) * t).toString(16).padStart(2, "0")).join(""); };
const MAP_DEF = ["#118DFF", "#12239E", "#E66C37", "#6B007B"];
const MAPSTYLE = { aerial: ["#5b7a4a", "#2b4a6b"], light: ["#f3f2f1", "#e6eff7"], gray: ["#e7e7e7", "#f8f8f8"], dark: ["#4a4948", "#262524"], road: ["#f4f1ea", "#bcd7ee"] };

async function drawMapVisual(v, body, r, token) {
  v._names = [];
  const t = v.type, f = v.fields, [W0, H0] = inner(body), W = W0, H = H0;
  const order = (window.MET && MET.geoOrder((f.groups || [])[0])) || (t === "filledmap" ? ["country", "region"] : t === "shapemap" ? ["region", "country"] : ["city", "region", "country"]); // the data category of the location column wins
  const serI = f.series?.length ? 1 : -1;
  const hasLocation = t !== "arcgis" || !!f.groups.length;
  let ix = hasLocation ? (serI + 1 || 1) : 0;
  const pathI = f.pathId?.length ? ix++ : -1, orderI = f.pointOrder?.length ? ix++ : -1;
  const sizeI = f.values.length ? ix++ : -1, latI = f.lat?.length ? ix++ : -1, lonI = f.lon?.length ? ix++ : -1;
  const fill = t === "filledmap" || t === "shapemap";
  const parts = r.rows.map((x) => ({ name: hasLocation ? x[0] : `${x[latI]}, ${x[lonI]}`, ser: serI > 0 ? bl(x[serI]) : null, val: sizeI >= 0 ? x[sizeI] : null, lat: latI >= 0 ? x[latI] : null, lon: lonI >= 0 ? x[lonI] : null, ex: x.slice(ix), path: pathI >= 0 ? x[pathI] : "", order: orderI >= 0 ? x[orderI] : null }));
  const series = serI > 0 ? [...new Set(parts.map((x) => x.ser))].sort((a, b) => a.localeCompare(b, "es", { sensitivity: "base" })) : [], serC = new Map(series.map((n, i) => [n, color(v, i, n)]));
  const okPt = (la, lo) => Number.isFinite(la) && Number.isFinite(lo) && Math.abs(la) <= 90 && Math.abs(lo) <= 180;
  const totals = new Map(); // con leyenda, el valor de cada ubicación se evalúa sin la serie: sumar porcentajes o recuentos distintos miente
  if (serI > 0 && sizeI >= 0 && hasLocation) {
    const q = queryFor(v);
    const res = await api("POST", "/api/query", { ...q, order: undefined, groups: q.groups.slice(0, 1), measures: q.measures.slice(0, 1) });
    if (token !== S.tick) return;
    res.rows.forEach(([name, val]) => totals.set(name, val));
  }
  const rows = serI < 0 ? parts : [...Map.groupBy(parts, (x) => x.name).values()].map((ps) => { // una ubicación por burbuja o forma; la leyenda la reparte
    const pt = ps.filter((x) => okPt(x.lat, x.lon)), nums = ps.filter((x) => typeof x.val === "number"), avg = (k) => (pt.length ? pt.reduce((a, x) => a + x[k], 0) / pt.length : null);
    return { name: ps[0].name, parts: ps, val: totals.get(ps[0].name) ?? null, lat: avg("lat"), lon: avg("lon"), ex: [], top: nums.reduce((p, x) => (!p || Math.abs(x.val) > Math.abs(p.val) ? x : p), null) || ps[0] };
  });
  const tipRows = (x, c) => { const vn = r.columns[sizeI] || "Valor", exN = r.columns.slice(ix); return [
    ...(x.parts ? x.parts.flatMap((p) => [[p.ser, p.val == null ? "—" : fv(v, p.val, vn), serC.get(p.ser)], ...p.ex.map((e, j) => [exN[j] + " · " + p.ser, fv(v, e, exN[j])])]) : x.val != null ? [[vn, fv(v, x.val, vn), c]] : []),
    ...(x.lat != null ? [["Latitud", nloc(x.lat, { maximumFractionDigits: 2 })], ["Longitud", nloc(x.lon, { maximumFractionDigits: 2 })]] : []), ...x.ex.map((e, j) => [exN[j], fv(v, e, exN[j])])]; };
  let miss = 0;
  rows.forEach((x) => {
    x.geo = geoResolve(x.name, order);
    if (okPt(x.lat, x.lon)) x.pt = [x.lon, x.lat];
    else if (x.geo) x.pt = x.geo.c;
    if (!x.pt && !x.geo) miss++;
  });
  v._names = series;
  const style = MAPSTYLE[fo(v, "mapopts", "style")] || MAPSTYLE.road, regionsOn = fo(v, "mapopts", "regions");
  // shape layer for choropleth: regions when most locations are regions (Shape map defaults to them), else countries
  const regHits = rows.filter((x) => x.geo && x.geo.kind === "region").length;
  const layer = fill ? (regHits > rows.length / 2 || (t === "shapemap" && regHits > 0) ? "region" : "country") : null;
  // projection fit
  let lonA = -180, lonB = 180, yA = mercY(-58), yB = mercY(80);
  const pts = rows.filter((x) => x.pt).map((x) => x.pt), shapes = fill ? rows.filter((x) => x.geo && x.geo.r && x.geo.kind === layer) : [];
  if (fo(v, "mapctl", "auto")) {
    const bb = [];
    if (shapes.length) shapes.forEach((x) => x.geo.r.forEach((rg) => { for (let i = 0; i < rg.length; i += 2) bb.push([rg[i] / 10, rg[i + 1] / 10]); }));
    else pts.forEach((p) => bb.push(p));
    if (bb.length) {
      // robust bbox for countries that cross the antimeridian (USA, Russia, Fiji): ignore ring points that are far from the median
      const med = bb.map((p) => p[0]).sort((a, b) => a - b)[bb.length >> 1];
      const use = bb.filter((p) => Math.abs(p[0] - med) < 120), q = use.length ? use : bb;
      let a = Math.min(...q.map((p) => p[0])), b = Math.max(...q.map((p) => p[0])), c = Math.min(...q.map((p) => p[1])), d = Math.max(...q.map((p) => p[1]));
      const padx = Math.max(8, (b - a) * 0.12), pady = Math.max(6, (d - c) * 0.12);
      lonA = Math.max(-180, a - padx); lonB = Math.min(180, b + padx); yA = mercY(Math.max(-58, c - pady)); yB = mercY(Math.min(80, d + pady));
    }
  }
  const sx = (W / ((lonB - lonA) * Math.PI / 180)), sy = (H / (yB - yA)), k0 = Math.min(sx, sy);
  const cxm = (lonA + lonB) / 2, cym = (yA + yB) / 2;
  const PX = (lon, lat) => [W / 2 + ((lon - cxm) * Math.PI / 180) * k0, H / 2 - (mercY(lat) - cym) * k0];
  const box = h("div", { class: "mapbox", style: `position:relative;width:100%;height:100%;overflow:hidden;background:${style[1]}` });
  const s = svg("svg", { width: W, height: H, class: "vz map-svg", role: "img", "aria-label": TD[t].label });
  const world = svg("g", { class: "world" }), dataG = svg("g", { class: "mapdata" });
  s.append(world, dataG);
  const bcol = fo(v, "mapopts", "borderColor"), bordersOn = fo(v, "mapopts", "borders");
  const pathOf = (g) => g.r.map((rg) => { let d = ""; for (let i = 0; i < rg.length; i += 2) { const [x, y] = PX(rg[i] / 10, rg[i + 1] / 10); d += (i ? "L" : "M") + x.toFixed(1) + " " + y.toFixed(1); } return d + "Z"; }).join("");
  if (fo(v, "mapopts", "grid")) for (let lo = -180; lo <= 180; lo += 30) { const [x] = PX(lo, 0); world.append(svg("line", { x1: x, x2: x, y1: 0, y2: H, stroke: "#00000014", class: "mgrid" })); }
  const stroke = { stroke: bordersOn ? bcol : "none", "stroke-width": 0.6, "vector-effect": "non-scaling-stroke" };
  const byGeo = new Map(shapes.map((x) => [x.geo, x]));
  // nombres de país del mapa base («Mostrar etiquetas»): solo los que caben en la anchura del país
  const names = [];
  const placeNames = () => { if (fo(v, "mapopts", "labels")) GEO.countries.forEach((c) => {
    if (c.a3 === "ATA") return;
    let a = 1e9, b = -1e9; c.r.reduce((p, x) => (x.length > p.length ? x : p)).forEach((x, i) => { if (!(i % 2)) { a = Math.min(a, x); b = Math.max(b, x); } });
    const [x, y] = PX(c.c[0], c.c[1]), e = svg("text", { x, y, "text-anchor": "middle", "font-size": 9, fill: INK, class: "mname", "pointer-events": "none" }, c.n);
    names.push({ e, room: ((b - a) / 10) * (Math.PI / 180) * k0, w: VZ.tw(c.n, 9) + 4 }); world.append(e);
  }); };
  // choropleth scale
  const vals = shapes.map((x) => x.val).filter((x) => typeof x === "number"), mn0 = num0(fo(v, "scale", "min")), mx0 = num0(fo(v, "scale", "max"));
  const lo = mn0 ?? (vals.length ? Math.min(...vals) : 0), hi = mx0 ?? (vals.length ? Math.max(...vals) : 1);
  const shade = (x) => { if (typeof x !== "number") return style[0]; const tt = Math.max(0, Math.min(1, (x - lo) / (hi - lo || 1))); return fo(v, "scale", "diverge") ? (tt < 0.5 ? lerpC(fo(v, "scale", "low"), fo(v, "scale", "mid"), tt * 2) : lerpC(fo(v, "scale", "mid"), fo(v, "scale", "high"), (tt - 0.5) * 2)) : lerpC(fo(v, "scale", "low"), fo(v, "scale", "high"), tt); };
  const drawShape = (g, extra = {}) => { const p = svg("path", { d: pathOf(g), fill: style[0], ...stroke, ...extra }); world.append(p); return p; };
  GEO.countries.forEach((c) => {
    if (c.a3 === "ATA") return;
    const hit = layer === "country" ? byGeo.get(c) : null;
    const p = drawShape(c, { class: "land" + (hit ? " fillshape mk" : ""), "data-n": c.n });
    if (hit) { p.setAttribute("fill", hit.top ? serC.get(hit.top.ser) : shade(hit.val)); wire(p, hit); }
  });
  if (regionsOn || layer === "region") GEO.regions.forEach((c) => {
    const hit = layer === "region" ? byGeo.get(c) : null;
    const p = drawShape(c, { class: "region" + (hit ? " fillshape mk" : ""), "data-n": c.n, "stroke-opacity": hit ? 1 : 0.7 });
    if (!hit) p.setAttribute("fill", "none");
    else { p.setAttribute("fill", hit.top ? serC.get(hit.top.ser) : shade(hit.val)); wire(p, hit); }
  });
  placeNames();
  function wire(el, x) {
    if (hasLocation) el.addEventListener("click", () => toggleCross(v, x.name));
    tip(v, el, () => [bl(x.name), tipRows(x)]);
    if (dimmed(v, x.name)) el.classList.add("dim");
  }
  // rutas: «Id. de ruta de acceso» junta los puntos y «Orden de puntos» dice por cuál pasa antes
  if (pathI >= 0 || orderI >= 0) for (const [id, ps] of Map.groupBy(parts, (x) => x.path)) {
    const pts_ = ps.slice().sort((a, b) => (typeof a.order === "number" ? a.order - b.order : String(a.order ?? "").localeCompare(String(b.order ?? ""), "es", { numeric: true })))
      .map((x) => (okPt(x.lat, x.lon) ? [x.lon, x.lat] : geoResolve(x.name, order)?.c)).filter(Boolean).map(([lon, lat]) => PX(lon, lat).join(","));
    if (pts_.length > 1) dataG.append(svg("polyline", { points: pts_.join(" "), fill: "none", stroke: MAP_DEF[0], "stroke-width": 2, "vector-effect": "non-scaling-stroke", class: "mroute", "data-path": String(id) }));
  }
  // bubbles
  const bubbles = [], pies = [];
  if (!fill) {
    const sz = rows.map((x) => (typeof x.val === "number" ? Math.abs(x.val) : null)), smax = Math.max(1e-9, ...sz.filter((x) => x != null)), maxR = fo(v, "bubbles", "size") / 2, minR = fo(v, "bubbles", "min") / 2, op = fo(v, "bubbles", "opacity") / 100;
    const list = rows.map((x, i) => ({ x, i })).filter((o) => o.x.pt).sort((a, b) => (sz[b.i] || 0) - (sz[a.i] || 0));
    list.forEach(({ x, i }) => {
      const [cx, cy] = PX(x.pt[0], x.pt[1]), rad = sz[i] == null ? Math.max(minR, 5) : minR + Math.sqrt(sz[i] / smax) * (maxR - minR);
      const ci = fo(v, "colors", "vary") ? i : 0, c = (!fo(v, "colors", "palette") || fo(v, "colors", "palette") === "default") && !themeColors() ? MAP_DEF[ci % 4] : color(v, ci, null); // Desktop 2.160: #118DFF, #12239E, #E66C37, #6B007B por categoría
      const split = x.parts?.filter((p) => p.val) || [], one = split.length < 2;
      if (!one) { // con leyenda la burbuja es un circular con una porción por serie
        const pie = svg("g", { class: "mpie" + (dimmed(v, x.name) ? " dim" : ""), "data-at": `${cx} ${cy}`, "pointer-events": "none" }), sum = split.reduce((a, p) => a + Math.abs(p.val), 0), at = (a) => `${rad * Math.sin(a)} ${-rad * Math.cos(a)}`;
        let a0 = 0;
        for (const p of split) { const a1 = a0 + (Math.abs(p.val) / sum) * 2 * Math.PI; pie.append(svg("path", { d: `M 0 0 L ${at(a0)} A ${rad} ${rad} 0 ${a1 - a0 > Math.PI ? 1 : 0} 1 ${at(a1)} Z`, fill: serC.get(p.ser), "fill-opacity": op, "data-s": p.ser })); a0 = a1; }
        pies.push(pie); dataG.append(pie);
      }
      const e = mk(v, dataG, "circle", { cx, cy, r: rad, fill: !one ? "transparent" : x.parts ? serC.get((split[0] || x.parts[0]).ser) : c, "fill-opacity": op, stroke: "#fff", "stroke-width": 1, "data-n": bl(x.name) }, x.name, () => [bl(x.name), tipRows(x, c)]);
      e.dataset.r0 = rad;
      bubbles.push(e);
      if (fo(v, "catlabels", "show") || fo(v, "bubbles", "labels")) dataG.append(svg("text", { x: cx + rad + 3, y: cy + 3, "font-size": 10, fill: DARK, class: "mlabel", "pointer-events": "none" }, bl(x.name)));
    });
  } else if (fo(v, "labels", "show")) {
    shapes.forEach((x) => { if (!x.geo.c) return; const [cx, cy] = PX(x.geo.c[0], x.geo.c[1]); dataG.append(svg("text", { x: cx, y: cy, "text-anchor": "middle", "font-size": fo(v, "labels", "fontSize"), fill: fo(v, "labels", "color"), class: "mlabel", "pointer-events": "none" }, fv(v, x.val, r.columns[sizeI] || ""))); });
  }
  // zoom / pan on the svg groups; bubbles keep their screen size
  const mv = (v._mv = v._mv || { k: 1, x: 0, y: 0 });
  let updateTiles;
  const apply = () => {
    const tr = `translate(${mv.x} ${mv.y}) scale(${mv.k})`;
    world.setAttribute("transform", tr); dataG.setAttribute("transform", tr);
    bubbles.forEach((e) => { e.setAttribute("r", e.dataset.r0 / mv.k); e.setAttribute("stroke-width", 1 / mv.k); });
    pies.forEach((e) => e.setAttribute("transform", `translate(${e.dataset.at}) scale(${1 / mv.k})`));
    names.forEach(({ e, room, w }) => { e.setAttribute("font-size", 9 / mv.k); e.style.display = room * mv.k > w ? "" : "none"; });
    updateTiles?.();
  };
  const zoomAt = (px, py, f_) => { const nk = Math.max(1, Math.min(40, mv.k * f_)), q = nk / mv.k; mv.x = px - (px - mv.x) * q; mv.y = py - (py - mv.y) * q; mv.k = nk; if (nk === 1) { mv.x = 0; mv.y = 0; } apply(); };
  if (fo(v, "mapctl", "pan")) {
    s.addEventListener("wheel", (e) => { e.preventDefault(); const b = s.getBoundingClientRect(); zoomAt(e.clientX - b.left, e.clientY - b.top, e.deltaY < 0 ? 1.25 : 0.8); }, { passive: false });
    let drag = null;
    s.addEventListener("pointerdown", (e) => { if (e.target.closest(".mk")) return; drag = [e.clientX, e.clientY, mv.x, mv.y]; s.setPointerCapture(e.pointerId); });
    s.addEventListener("pointermove", (e) => { if (!drag) return; mv.x = drag[2] + e.clientX - drag[0]; mv.y = drag[3] + e.clientY - drag[1]; apply(); });
    s.addEventListener("pointerup", () => (drag = null));
  }
  box.append(s);
  const lp = fo(v, "legend", "position"), legendAt = `font-size:${fo(v, "legend", "fontSize")}px;color:${fo(v, "legend", "color")};inset:auto;${/^top/.test(lp) ? "top:6px;" : /^bottom/.test(lp) ? "bottom:18px;" : "top:50%;"}${/right$/.test(lp) ? "right:6px;" : /left$/.test(lp) ? "left:6px;" : "left:50%;"}transform:translate(${/^(top|bottom)$/.test(lp) ? "-50%" : "0"},${/^(left|right)$/.test(lp) ? "-50%" : "0"})`;
  if (series.length && fo(v, "legend", "show")) box.append(h("div", { class: "maplegend series vlegend line", style: legendAt }, series.map((n) => h("span", { class: "li", title: n }, h("i", { style: `background:${serC.get(n)}` }), n))));
  if (hasLocation && fo(v, "mapctl", "lasso")) { // lazo: selecciona las ubicaciones cuyo centro queda dentro del trazo
    let on = false, path = null;
    const at = (e) => { const b = s.getBoundingClientRect(); return [(e.clientX - b.left - mv.x) / mv.k, (e.clientY - b.top - mv.y) / mv.k]; }, line = svg("polygon", { class: "lasso", fill: "#2f80ed22", stroke: "#2f80ed", "vector-effect": "non-scaling-stroke", "pointer-events": "none" });
    const button = h("button", { title: tr("Selección de lazo"), "aria-label": tr("Selección de lazo"), "aria-pressed": "false", "data-mz": "lasso", onclick: () => { on = !on; button.setAttribute("aria-pressed", String(on)); s.style.cursor = on ? "crosshair" : ""; } }, "◌");
    s.addEventListener("pointerdown", (e) => { if (!on) return; e.stopImmediatePropagation(); path = [at(e)]; dataG.append(line); }, true);
    s.addEventListener("pointermove", (e) => { if (!path) return; path.push(at(e)); line.setAttribute("points", path.join(" ")); }, true);
    s.addEventListener("pointerup", () => {
      if (!path) return;
      const poly = path, g = f.groups[0]; path = null; line.remove();
      const inside = ([x, y]) => poly.reduce((r, [x1, y1], i) => { const [x2, y2] = poly[(i + 1) % poly.length]; return (y1 > y) !== (y2 > y) && x < ((x2 - x1) * (y - y1)) / (y2 - y1) + x1 ? !r : r; }, false);
      const values = rows.filter((x) => x.pt && inside(PX(x.pt[0], x.pt[1]))).map((x) => x.name);
      const cross = values.length ? { vid: v.id, page: S.page, table: g.table, column: g.column, values } : null;
      setTimeout(() => { S.cross = cross; renderCanvas(); }); // después del clic que cierra el trazo, que limpia la selección
    }, true);
    box.append(h("div", { class: "mctl", style: "right:auto;left:8px" }, button));
  }
  if (fo(v, "mapctl", "zoom")) box.append(h("div", { class: "mctl" }, h("button", { title: tr("Acercar"), "aria-label": tr("Acercar"), "data-mz": "in", onclick: () => zoomAt(W / 2, H / 2, 1.5) }, ico("plus", 12)), h("button", { title: tr("Alejar"), "aria-label": tr("Alejar"), "data-mz": "out", onclick: () => zoomAt(W / 2, H / 2, 1 / 1.5) }, ico("minus", 12)), h("button", { title: tr("Ver todo"), "aria-label": tr("Ver todo"), "data-mz": "home", onclick: () => { mv.k = 1; mv.x = mv.y = 0; apply(); } }, ico("fit", 12))));
  if (fill && !series.length && fo(v, "legend", "show") && vals.length) box.append(h("div", { class: "maplegend", style: legendAt }, h("div", {}, r.columns[sizeI] || "Valor"), h("div", { class: "grad", style: `background:linear-gradient(90deg,${fo(v, "scale", "low")},${fo(v, "scale", "diverge") ? fo(v, "scale", "mid") + "," : ""}${fo(v, "scale", "high")})` }), h("div", { class: "gl" }, h("span", {}, fv(v, lo, r.columns[sizeI] || "")), h("span", {}, fv(v, hi, r.columns[sizeI] || "")))));
  if (miss) box.append(h("div", { class: "mapnote", title: tr("El mapa sin conexión no puede geocodificar nombres que no están en su diccionario; usa Latitud y Longitud.") }, tr("{0} ubicación(es) sin resolver", miss)));
  const attr = h("div", { class: "mapattr" }, t === "azuremap" ? tr("Mapa de Azure (sin conexión): mapa base vectorial incluido · Natural Earth") : tr("Mapa base sin conexión · Natural Earth"));
  box.append(attr);
  if (!fill) updateTiles = connectMapLayer(box, world, attr, () => {
    const [x] = PX(-180, 0);
    return { left: x * mv.k + mv.x, top: (H / 2 - (Math.PI - cym) * k0) * mv.k + mv.y, span: 2 * Math.PI * k0 * mv.k };
  }, W, H, fo(v, "mapopts", "style"), t);
  body.append(box);
  apply();
}
DRAW.map = DRAW.filledmap = DRAW.shapemap = DRAW.azuremap = DRAW.arcgis = drawMapVisual;

/* ---------- placeholders (visuals that need a runtime Binam Data does not have) ---------- */
const PH_TEXT = {
  rvis: ["Objeto visual de script de R", tr("Binam Data no incluye un entorno de R, así que este visual no puede ejecutar el script. Se conserva el diseño y los campos para que el informe se pueda abrir en la aplicación original.")],
  pyvis: ["Objeto visual de Python", tr("Binam Data no incluye un entorno de Python, así que este visual no puede ejecutar el script. Se conserva el diseño y los campos para que el informe se pueda abrir en la aplicación original.")],
  paginated: ["Informe paginado", tr("Los informes paginados (RDL) se publican y se renderizan en un servicio de informes en la nube. Binam Data funciona sin conexión y no puede mostrarlos.")],
  powerapps: ["Power Apps", tr("Este visual incrusta una aplicación de Power Apps desde la nube y necesita iniciar sesión en Microsoft 365. No está disponible sin conexión.")],
  automate: ["Power Automate", tr("Este visual lanza flujos de Power Automate desde el servicio en la nube y necesita iniciar sesión en Microsoft 365. No está disponible sin conexión.")],
};
function drawPlaceholder(v, body) {
  const [title, msg] = PH_TEXT[v.type], flds = Object.values(v.fields).flat().map((x) => x.alias || x.name || x.column);
  v._names = [];
  body.className = "vb";
  body.append(h("div", { class: "phv", "data-ph": v.type }, ico(TD[v.type].icon, 34), h("h3", {}, title), h("p", {}, msg),
    v.type === "rvis" || v.type === "pyvis" ? h("textarea", { readonly: true, "aria-label": "Script", value: v.type === "rvis" ? "# dataset <- data.frame(" + flds.join(", ") + ")\n# plot(dataset)" : "# dataset = pandas.DataFrame(" + flds.join(", ") + ")\n# dataset.plot()" }) : null,
    flds.length ? h("div", { class: "fl" }, "Campos: " + flds.join(", ")) : null));
}
for (const t of PLACEHOLDER) DRAW[t] = drawPlaceholder;

/* ---------- Key influencers ---------- */
async function drawKeyInf(v, body, r, token) {
  v._names = [];
  const spec = specOf(v.fields.values.slice(0, 1)), cols = v.fields.groups.slice(0, 4), filters = filtersFor(v);
  if (!cols.length) { body.append(h("p", { class: "muted" }, tr("Añade al menos un campo en «Explicar por»."))); return; }
  const q = (groups) => api("POST", "/api/query", { groups, measures: spec, filters, limit: 0 });
  const expand = (v.fields.expandBy || []).map((c) => [c.table, c.column]);
  const per = await Promise.all(cols.map((c) => q([[c.table, c.column], ...expand])));
  if (token !== S.tick) return;
  const mname = per[0].columns.at(-1);
  const inf = [];
  // con «Expandir por», cada categoría vale la media de sus combinaciones
  const groups = per.map((res) => [...Map.groupBy(res.rows.filter((x) => Number.isFinite(x.at(-1))), (x) => x[0])].map(([cat, xs]) => [cat, xs.reduce((a, x) => a + x.at(-1), 0) / xs.length]));
  const bases = groups.map((rows) => rows.length ? rows.reduce((sum, [, value]) => sum + value, 0) / rows.length : 0);
  groups.forEach((rows, ci) => {
    const base = bases[ci];
    if (rows.length < 2) return;
    for (const [cat, val] of rows) {
      if (val !== base) inf.push({ ci, col: cols[ci].column, cat, delta: val - base, base });
    }
  });
  inf.sort((a, b) => Math.abs(b.delta) - Math.abs(a.delta));
  // Desktop pregunta qué influye en que la medida aumente o disminuya (notes/68 R141)
  const dir = v._kdir || "up";
  body.append(h("div", { class: "kinf-tabs" }, h("b", { class: "on" }, "Elementos influyentes clave"), h("span", { title: tr("Aún no disponible") }, "Segmentos principales")),
    h("div", { class: "kinf-q" }, tr("¿Qué influye en {0} para ", mname), h("select", { "aria-label": tr("Dirección"), onchange: (e) => { v._kdir = e.target.value; v._ki = 0; redrawVisual(v); } }, [["up", "Aumento"], ["down", "Disminución"]].map(([k, n]) => h("option", { value: k, selected: k === dir }, n))), "?"));
  const top = inf.filter((o) => (dir === "up" ? o.delta > 0 : o.delta < 0)).slice(0, fo(v, "kinf", "rows")), sel = Math.min(v._ki || 0, Math.max(0, top.length - 1)), fs = fo(v, "kinf", "fontSize"), up = fo(v, "kinf", "up"), dn = fo(v, "kinf", "down");
  const left = h("div", { class: "kl" }, h("h4", {}, tr("{0} frente a la media de las categorías", mname)), top.map((o, i) => {
    const c = o.delta > 0 ? up : dn;
    return h("div", { class: "ki" + (i === sel ? " on" : ""), "data-ki": i, onclick: () => { v._ki = i; redrawVisual(v); } },
      h("span", { class: "ar", style: `color:${c}` }, ico(o.delta > 0 ? "caretUp" : "caret", 10)), h("span", {}, `${o.col} es ${bl(o.cat)}`),
      h("b", { style: `color:${c}` }, (o.delta > 0 ? "+" : "") + fv(v, o.delta, mname)));
  }));
  const right = h("div", { class: "kr" });
  if (top.length && fo(v, "kinf", "chart")) {
    const o = top[sel], rows = groups[o.ci].slice(0, 14), W = 300, rh = 20, H = rows.length * rh + 22;
    const sv = svg("svg", { width: "100%", viewBox: `0 0 ${W} ${H}`, class: "vz kinf-chart" });
    const L = 90, values = [0, o.base, ...rows.map(([, val]) => val)];
    const lo = Math.min(...values), hi = Math.max(...values);
    const bx = (x) => L + ((x - lo) / (hi - lo || 1)) * (W - L - 50);
    rows.forEach(([cat, val], i) => {
      const c = val >= o.base ? up : dn, end = bx(val), zero = bx(0);
      sv.append(tx(L - 4, i * rh + 14, VZ.cut(bl(cat), L - 6, fs - 1), { a: "end", fs: fs - 1 }),
        svg("rect", { x: Math.min(zero, end), y: i * rh + 4, width: Math.max(1, Math.abs(end - zero)), height: 12, fill: cat === o.cat ? c : hexA(c, 0.45), class: "kbar mk" }),
        tx(Math.max(zero, end) + 3, i * rh + 14, fv(v, val, mname), { fs: fs - 1 }));
    });
    sv.append(svg("line", { x1: bx(o.base), x2: bx(o.base), y1: 0, y2: rows.length * rh, stroke: "#605e5c", "stroke-dasharray": "3 3" }), tx(bx(o.base), H - 4, `Referencia: ${fv(v, o.base, mname)}`, { a: "middle", fs: fs - 2, c: INK }));
    right.append(h("h4", {}, `${mname} por ${o.col}`), sv);
  }
  body.append(h("div", { class: "kinf", style: `font-size:${fs}px` }, left, right));
  if (!top.length) left.append(h("p", { class: "muted" }, tr("No hay suficientes datos para calcular influenciadores.")));
}
DRAW.keyinf = drawKeyInf;

/* ---------- Decomposition tree ---------- */
async function drawDecomp(v, body, r, token) {
  v._names = [];
  const cols = v.fields.groups.slice(0, 4), spec = specOf(v.fields.values.slice(0, 1)), tipSpec = specOf(v.fields.tooltips);
  const fs = fo(v, "tree", "fontSize"), maxN = fo(v, "tree", "max"), asc = fo(v, "tree", "order") === "asc";
  const filters = filtersFor(v), st = (v._dt = v._dt || { dim: [], key: [] });
  const wrap = h("div", { class: "dtree", style: `font-size:${fs}px` });
  const mname = r.columns[0], total = r.rows[0]?.[0];
  wrap.append(h("div", { class: "dcol" }, h("h4", {}, "Analizar"), h("div", { class: "dn root", "data-lvl": 0 }, h("small", {}, mname), h("b", {}, fv(v, total, mname)), h("i", { style: `width:100%;background:${fo(v, "tree", "bar")}` }))));
  const used = [], path = [];
  // Desktop abre solo la raíz; el primer nivel sale con «+» (notes/68 R141)
  if (!st.open && cols.length) wrap.querySelector(".dn.root").append(h("button", { type: "button", class: "dexp", "aria-label": tr("Expandir"), onclick: () => { st.open = true; redrawVisual(v); } }, "+"));
  for (let lv = 0; st.open && lv < cols.length; lv++) {
    const free = cols.map((_, i) => i).filter((i) => !used.includes(i));
    const dim = free.includes(st.dim[lv]) ? st.dim[lv] : free[0];
    st.dim[lv] = dim;
    const col = cols[dim];
    const result = await api("POST", "/api/query", {
      groups: [[col.table, col.column]], measures: spec.concat(tipSpec), filters: filters.concat(path),
      order: { col: 1, desc: !asc }, limit: maxN + 1,
    });
    if (token !== S.tick) return;
    const nodes = result.rows.filter(([, val]) => Number.isFinite(val));
    const more = nodes.length > maxN;
    const visible = nodes.slice(0, maxN);
    const max = Math.max(1e-9, ...visible.map(([, val]) => Math.abs(val)));
    const selected = st.key.length > lv;
    const head = h("select", { "aria-label": tr("Dividir por"), "data-lvl-sel": lv, onchange: (e) => {
      st.dim[lv] = +e.target.value;
      st.key.length = lv;
      st.dim.length = lv + 1;
      redrawVisual(v);
    } }, free.map((i) => h("option", { value: i, selected: i === dim }, cols[i].column)));
    wrap.append(h("div", { class: "dcol", "data-lvl": lv + 1 }, h("h4", {}, head), visible.map(([key, val, ...tips]) => {
      const active = selected && key === st.key[lv];
      return h("button", { type: "button", class: "dn" + (active ? " on" : ""), "data-key": String(key), "aria-pressed": String(active), title: tips.map((t, i) => `${result.columns[2 + i]}: ${fv(v, t, result.columns[2 + i])}`).join("\n") || null, onclick: () => {
        st.key.length = lv;
        if (!active) st.key.push(key);
        redrawVisual(v);
      } }, h("small", {}, bl(key)), h("b", {}, fv(v, val, mname)),
      h("i", { style: `width:${Math.abs(val) / max * 100}%;background:${fo(v, "tree", active ? "sel" : "bar")}` }));
    }), more ? h("small", { class: "muted" }, tr("Hay más categorías")) : null));
    if (!selected || !visible.some(([key]) => key === st.key[lv])) break;
    used.push(dim);
    path.push({ table: col.table, column: col.column, values: [st.key[lv]] });
  }
  body.append(wrap);
}
DRAW.decomp = drawDecomp;

/* ---------- Smart narrative: text generated from the data ---------- */
function narrative(v, r, grand = []) {
  const rows = r.rows, names = r.columns.slice(1), cat = r.columns[0], out = [], B = (x) => ({ b: x });
  if (!rows.length) return [[tr("Sin datos para resumir.")]];
  names.forEach((m, mi) => {
    const a = rows.map((x) => [x[0], x[mi + 1]]).filter((x) => typeof x[1] === "number");
    if (!a.length) return;
    const sum = a.reduce((s, x) => s + x[1], 0), whole = typeof grand[mi] === "number" ? grand[mi] : null, part = whole && a.every((x) => x[1] * whole >= 0) && Math.abs(sum - whole) <= Math.abs(whole) * 1e-6, avg = sum / a.length, hi = a.reduce((p, x) => (x[1] > p[1] ? x : p)), lo = a.reduce((p, x) => (x[1] < p[1] ? x : p)), f_ = (x) => fv(v, x, m);
    const end = (s) => (s.endsWith(".") ? "" : "."), seg = [...(whole == null ? [] : [mi ? tr("Además, el total de ") : tr("El total de "), B(m), " es ", B(f_(whole)), " en ", B(a.length + " " + cat), ". "]), B(bl(hi[0])), tr(" tiene el valor más alto ("), B(f_(hi[1])), part ? `, ${dec1((hi[1] / whole) * 100)} % del total` : "", ") y ", B(bl(lo[0])), tr(" el más bajo ("), B(f_(lo[1])), tr("). El promedio es "), B(f_(avg)), end(f_(avg))];
    if (fo(v, "text", "trend") && a.length >= 4) { const d = a[a.length - 1][1] - a[0][1], pc = a[0][1] ? (d / Math.abs(a[0][1])) * 100 : null; seg.push(tr(" De "), B(bl(a[0][0])), " a ", B(bl(a[a.length - 1][0])), " ", d >= 0 ? "aumenta" : "disminuye", " ", B(f_(Math.abs(d))), pc != null ? ` (${dec1(Math.abs(pc))} %)` : "", pc != null ? "." : end(f_(Math.abs(d)))); }
    out.push(seg.filter((x) => x !== ""));
  });
  return out;
}
// total real: la suma de las categorías no sirve para promedios, porcentajes ni recuentos distintos
async function grandTotal(v) {
  const { groups, order, ...rest } = queryFor(v);
  return (await api("POST", "/api/query", { ...rest, groups: [], limit: 1 })).rows[0] || [];
}
async function drawSmart(v, body, r, token) {
  v._names = [];
  const grand = await grandTotal(v);
  if (token !== S.tick) return;
  const bold = fo(v, "text", "bold"), hi = fo(v, "text", "hi"), paras = narrative(v, r, grand);
  body.append(h("div", { class: "smart", style: `font-size:${fo(v, "text", "fontSize")}px;color:${fo(v, "text", "color")}` }, paras.map((p) => h("p", {}, p.map((seg) => (typeof seg === "string" ? seg : h("span", { class: "nv", style: `color:${hi};${bold ? "font-weight:600" : ""}` }, seg.b)))))));
}
DRAW.smart = drawSmart;

// las cifras con «mill.» ya traen punto
const dot = (s) => (s.endsWith(".") ? s : s + ".");

/* ---------- Q&A over the visual's own fields ---------- */
function qaAnswer(v, r, q, grand = []) {
  const t = GEOI.nz(q), names = r.columns.slice(1), cat = r.columns[0];
  if (!t) return null;
  let mi = names.findIndex((n) => t.includes(GEOI.nz(n)) || (window.MET && MET.syns(n).some((s) => t.includes(GEOI.nz(s))))); // a Q&A synonym names the field too
  if (mi < 0) mi = 0;
  const m = names[mi], a = r.rows.map((x) => [x[0], x[mi + 1]]).filter((x) => typeof x[1] === "number");
  if (!a.length) return { text: tr("No hay datos numéricos para responder.") };
  const srt = [...a].sort((x, y) => y[1] - x[1]), sum = a.reduce((s, x) => s + x[1], 0), f_ = (x) => fv(v, x, m), topN = /top\s*(\d+)|(\d+)\s*(mejores|primeros)/.exec(t);
  if (topN) { const n = +(topN[1] || topN[2]); return { text: `Los ${n} principales de ${cat} por ${m}:`, bars: srt.slice(0, n), m }; }
  if (/(mayor|maxim|mas alto|mejor|top)/.test(t)) return { text: dot(`${srt[0][0]} tiene el mayor ${m}: ${f_(srt[0][1])}`) };
  if (/(menor|minim|mas bajo|peor)/.test(t)) return { text: dot(`${srt[srt.length - 1][0]} tiene el menor ${m}: ${f_(srt[srt.length - 1][1])}`) };
  if (/(promedio|media|average)/.test(t)) return { text: dot(`El promedio de ${m} es ${f_(sum / a.length)}`) };
  // «cuantos X» cuenta valores; el total es siempre la medida sin agrupar, nunca la suma de filas
  if (!/(total|suma)/.test(t) && /(cuant[oa]s|numero de|recuento|count)/.test(t) && (t.includes(GEOI.nz(cat)) || !t.includes(GEOI.nz(m)))) return { text: `Hay ${a.length + (r.truncated || 0)} valores de ${cat}.` };
  if (/(total|suma|cuant[oa])/.test(t)) return { text: typeof grand[mi] === "number" ? dot(`El total de ${m} es ${f_(grand[mi])}`) : `No se puede calcular el total de ${m}.` };
  const hit = a.find((x) => t.includes(GEOI.nz(String(x[0]))));
  if (hit) return { text: `${hit[0]}: ${f_(hit[1])} de ${m}.` };
  return { text: `${m} por ${cat}:`, bars: srt.slice(0, 12), m };
}
async function drawQA(v, body, r, token) {
  v._names = [];
  const grand = await grandTotal(v);
  if (token !== S.tick) return;
  const names = r.columns.slice(1), cat = r.columns[0], m0 = names[0] || "valor";
  const sug = [`total de ${m0}`, `${m0} por ${cat}`, `${cat} con mayor ${m0}`, `promedio de ${m0}`, `top 3 ${cat} por ${m0}`];
  const ans = h("div", { class: "qa-out", "aria-live": "polite" });
  const show = (q) => {
    v._qq = q; ans.replaceChildren();
    const a = qaAnswer(v, r, q, grand);
    if (!a) return;
    ans.append(h("div", { class: "qa-a" }, a.text));
    if (a.bars) { const mx = Math.max(1e-9, ...a.bars.map((x) => Math.abs(x[1]))); ans.append(h("div", { class: "qb" }, a.bars.flatMap(([k, x]) => [h("span", {}, String(k)), h("i", { style: `width:${(Math.abs(x) / mx) * 100}%;background:${color(v, 0)}` }), h("b", {}, fv(v, x, a.m))]))); }
  };
  const inp = h("input", { class: "qi", type: "text", placeholder: fo(v, "qabox", "placeholder"), "aria-label": tr("Pregunta"), value: v._qq || "", onkeydown: (e) => { if (e.key === "Enter") show(inp.value); } });
  body.append(h("div", { class: "qav", style: `font-size:${fo(v, "qabox", "fontSize")}px;color:${fo(v, "qabox", "color")}` }, inp, fo(v, "qabox", "suggest") ? h("div", { class: "qs" }, sug.map((s) => h("button", { onclick: () => { inp.value = s; show(s); } }, s))) : null, ans));
  if (v._qq) show(v._qq);
}
DRAW.qa = drawQA;

/* ---------- Goals (scorecard) ---------- */
function drawGoals(v, body, r) {
  v._names = [];
  const hasT = r.columns.length > 2, hi = fo(v, "goals", "good") === "high", risk = fo(v, "goals", "risk") / 100, fs = fo(v, "goals", "fontSize");
  const stat = (val, tg) => { if (tg == null || !tg) return ["Sin objetivo", "#8a8886", null]; const p = hi ? val / tg : tg / (val || 1e-9); return p >= 1 ? ["En curso", fo(v, "goals", "onTrack"), Math.min(1, p)] : p >= risk ? ["En riesgo", fo(v, "goals", "atRisk"), p] : ["Retrasado", fo(v, "goals", "behind"), Math.max(0, p)]; };
  body.append(h("div", { class: "goalsv", style: `font-size:${fs}px` }, h("table", {}, h("thead", {}, h("tr", {}, h("th", {}, r.columns[0]), h("th", {}, r.columns[1]), hasT ? h("th", {}, r.columns[2]) : null, h("th", {}, "Estado"), h("th", {}, "Progreso"))),
    h("tbody", {}, r.rows.map((x) => { const [lab, c, p] = stat(x[1], hasT ? x[2] : null); return h("tr", { onclick: () => toggleCross(v, x[0]), class: S.cross?.vid === v.id && S.cross.values.includes(x[0]) ? "pick" : "" }, h("td", {}, bl(x[0])), h("td", {}, fv(v, x[1], r.columns[1])), hasT ? h("td", {}, fv(v, x[2], r.columns[2])) : null, h("td", {}, h("span", { class: "st", style: `background:${c}` }, lab)), h("td", {}, p == null ? "" : h("div", { class: "pb" }, h("i", { style: `width:${Math.round(p * 100)}%;background:${c}` })))); })))));
}
DRAW.goals = drawGoals;

/* ---------- "Obtener más objetos visuales" ---------- */
function openMoreViz() {
  if (document.querySelector(".mvback")) return;
  const close = () => { back.remove(); document.removeEventListener("keydown", esc); }, esc = (e) => e.key === "Escape" && close();
  const list = h("div", { class: "mvg" });
  const sourceStatus = h("div", { class: "mvn", role: "status" });
  const paint = (q = "") => list.replaceChildren(...GRID.filter((t) => TD[t].label.toLowerCase().includes(q.toLowerCase())).map((t) => h("div", { class: "mvc", "data-mv": t }, ico(TD[t].icon, 22), h("span", {}, TD[t].label), h("button", { onclick: () => { addVisual(t); close(); } }, "Agregar"))));
  const back = h("div", { class: "mvback", onclick: (e) => e.target === back && close() }, h("div", { class: "mvdlg", role: "dialog", "aria-modal": "true", "aria-label": tr("Objetos visuales") },
    h("header", {}, h("h2", {}, "Objetos visuales"), h("input", { type: "search", placeholder: tr("Buscar"), "aria-label": tr("Buscar objetos visuales"), oninput: (e) => paint(e.target.value) }), h("button", { "aria-label": tr("Cerrar"), onclick: close }, ico("xmark", 13))),
    h("div", { class: "mvb" },
      h("button", { onclick: () => CustomVisual.pick() }, tr("Desde un archivo")),
      h("button", { onclick: () => CustomVisual.appSource(sourceStatus) }, "AppSource"),
      sourceStatus,
      h("p", { class: "mvn" }, tr("Los archivos .pbiviz se guardan en el informe como recursos inactivos.")),
      list)));
  paint();
  document.body.append(back);
  document.addEventListener("keydown", esc);
}
window.openMoreViz = openMoreViz;
