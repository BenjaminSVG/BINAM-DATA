use crate::{fail, network::NetworkSettings, network_credentials as credentials, ok, Resp};
use base64::Engine;
use pq_m::{NetworkPolicy, OutboundCancel, TileBatch, TileReply, AZURE_MAPS_ORIGIN};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ARCGIS_ORIGIN: &str = "https://static-map-tiles-api.arcgis.com";
const PREFIX: &str = "/arcgis/rest/services/static-basemap-tiles-service/v1/arcgis";
const CACHE_BYTES: usize = 64 << 20;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Provider {
    Arcgis,
    Azure,
}

impl Provider {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Arcgis => "arcgis",
            Self::Azure => "azure",
        }
    }

    fn origin(self) -> &'static str {
        match self {
            Self::Arcgis => ARCGIS_ORIGIN,
            Self::Azure => AZURE_MAPS_ORIGIN,
        }
    }

    fn quota(self) -> (&'static str, u64) {
        match self {
            Self::Arcgis => ("quota", 1_500_000),
            Self::Azure => ("azure_quota", 60_000),
        }
    }
}

fn selection(value: &Value) -> Option<Provider> {
    serde_json::from_value(value.clone()).ok()
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Style {
    Navigation,
    LightGray,
    Dark,
    Aerial,
}

#[derive(Deserialize)]
struct Batch {
    provider: Provider,
    style: Style,
    z: u8,
    tiles: Vec<[u32; 2]>,
}

impl Batch {
    fn parse(body: &[u8]) -> Option<Self> {
        let batch: Self = serde_json::from_slice(body).ok()?;
        if batch.z > 19 || batch.tiles.is_empty() || batch.tiles.len() > 48 {
            return None;
        }
        if matches!(
            (batch.provider, batch.style),
            (Provider::Arcgis, Style::Dark | Style::Aerial)
        ) || (matches!(batch.style, Style::Aerial) && batch.z == 0)
        {
            return None;
        }
        let n = 1 << batch.z;
        batch
            .tiles
            .iter()
            .flatten()
            .all(|&axis| axis < n)
            .then_some(batch)
    }

    fn azure_tileset(&self) -> &'static str {
        match self.style {
            Style::Navigation | Style::LightGray => "microsoft.base.road",
            Style::Dark => "microsoft.base.darkgrey",
            Style::Aerial => "microsoft.imagery",
        }
    }

    fn arcgis_metadata(&self) -> String {
        let name = if matches!(self.style, Style::LightGray) {
            "light-gray"
        } else {
            "navigation"
        };
        format!("{PREFIX}/{name}/static")
    }

    fn paths(&self) -> Vec<String> {
        let path = self.arcgis_metadata();
        let z = self.z;
        self.tiles
            .iter()
            .map(|[x, y]| match self.provider {
                Provider::Arcgis => format!("{path}/tile/{z}/{y}/{x}"),
                Provider::Azure => format!(
                    "/map/tile?api-version=2024-04-01&tilesetId={}&zoom={z}&x={x}&y={y}&tileSize=256",
                    self.azure_tileset()
                ),
            })
            .collect()
    }

    fn metadata(&self) -> Vec<String> {
        if self.provider == Provider::Arcgis {
            return vec![self.arcgis_metadata()];
        }
        // Use tile edges so the provider receives only the areas requested as tiles.
        let width = 1u32 << self.z;
        let n = f64::from(width);
        let lon = |edge| 360.0 * f64::from(edge) / n - 180.0;
        let lat = |edge| {
            let mercator = std::f64::consts::PI * (1.0 - 2.0 * f64::from(edge) / n);
            mercator.sinh().atan().to_degrees()
        };
        let north = self.tiles.iter().map(|tile| tile[1]).min().unwrap();
        let south = self.tiles.iter().map(|tile| tile[1]).max().unwrap() + 1;
        let mut columns: Vec<_> = self.tiles.iter().map(|tile| tile[0]).collect();
        columns.sort_unstable();
        columns.dedup();
        let split = columns
            .windows(2)
            .enumerate()
            .max_by_key(|(_, pair)| pair[1] - pair[0]);
        let spans = match split {
            Some((index, pair))
                if columns[0] == 0
                    && *columns.last().unwrap() + 1 == width
                    && pair[1] - pair[0] > 1 =>
            {
                vec![&columns[..=index], &columns[index + 1..]]
            }
            _ => vec![columns.as_slice()],
        };
        spans.into_iter()
            .map(|span| format!(
                "/map/attribution?api-version=2024-04-01&tilesetId={}&zoom={}&bounds={:.6},{:.6},{:.6},{:.6}",
                self.azure_tileset(), self.z,
                lon(span[0]), lat(south), lon(span[span.len() - 1] + 1), lat(north)
            ))
            .collect()
    }
}

type Cached = (String, Instant, Arc<str>);

#[derive(Default)]
struct Cache {
    entries: VecDeque<Cached>,
    bytes: usize,
}

impl Cache {
    fn get(&mut self, key: &str) -> Option<Arc<str>> {
        let index = self.entries.iter().position(|(path, _, _)| path == key)?;
        let entry = self.entries.remove(index)?;
        if entry.1 <= Instant::now() {
            self.bytes -= entry.2.len() + entry.0.len();
            return None;
        }
        let value = entry.2.clone();
        self.entries.push_back(entry);
        Some(value)
    }

    fn put(&mut self, path: String, value: Arc<str>, lifetime: Option<Duration>) {
        let Some(lifetime) = lifetime.filter(|age| !age.is_zero()) else {
            return;
        };
        if let Some(index) = self.entries.iter().position(|(key, _, _)| *key == path) {
            let (key, _, old) = self.entries.remove(index).unwrap();
            self.bytes -= key.len() + old.len();
        }
        self.bytes += value.len() + path.len();
        self.entries
            .push_back((path, Instant::now() + lifetime, value));
        while self.bytes > CACHE_BYTES {
            let (key, _, evicted) = self.entries.pop_front().unwrap();
            self.bytes -= key.len() + evicted.len();
        }
    }
}

#[derive(Default)]
pub(crate) struct Maps {
    approved: Option<Provider>,
    cancel: OutboundCancel,
    cache: Arc<Mutex<Cache>>,
    active: Arc<AtomicBool>,
}

impl Drop for Maps {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Maps {
    fn invalidate(&mut self) {
        self.cancel.cancel();
        self.cancel = OutboundCancel::default();
        self.cache = Arc::default();
    }

    pub(crate) fn network_changed(&mut self, network: &NetworkSettings) {
        if !network.allowed() {
            self.approved = None;
            self.invalidate();
        }
    }

    pub(crate) fn route(
        &mut self,
        network: &mut NetworkSettings,
        req: tiny_http::Request,
        guard: bool,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) {
        let body = zeroize::Zeroizing::new(body);
        if !guard {
            respond(
                req,
                fail(403, "Los mapas en línea requieren una sesión local."),
            );
            return;
        }
        if method == "POST" && path == "/api/maps/tiles" {
            match self.prepare(network, &body) {
                Ok(job) => {
                    self.active.store(true, Ordering::Release);
                    let active = self.active.clone();
                    if thread::Builder::new()
                        .name("binam-maps".into())
                        .spawn(move || {
                            let reply =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    job.run()
                                }))
                                .unwrap_or_else(|_| state("fallo"));
                            active.store(false, Ordering::Release);
                            respond(req, reply);
                        })
                        .is_err()
                    {
                        self.active.store(false, Ordering::Release);
                    }
                }
                Err(reply) => respond(req, reply),
            }
            return;
        }
        let reply = self.settings(network, method, path, &body);
        drop(body);
        respond(req, reply);
    }

    fn state(
        &self,
        network: &NetworkSettings,
        provider: Option<Provider>,
        has_key: bool,
    ) -> &'static str {
        if provider.is_none() {
            "sin_conexion"
        } else if !network.allowed() {
            "sin_red"
        } else if !has_key {
            "sin_clave"
        } else if self.approved != provider {
            "sin_aprobar"
        } else {
            "ok"
        }
    }

    fn settings(
        &mut self,
        network: &mut NetworkSettings,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Resp {
        let change = match (method, path) {
            ("GET", "/api/maps/settings") => Ok(()),
            ("PUT", "/api/maps/settings") => {
                let value = serde_json::from_slice::<Value>(body).unwrap_or_default();
                let Some(provider @ ("arcgis" | "azure" | "offline")) = value["provider"].as_str()
                else {
                    return fail(400, "Proveedor de mapas no válido.");
                };
                self.invalidate();
                self.approved = None;
                network.write(|settings| {
                    if !settings["maps"].is_object() {
                        settings["maps"] = json!({});
                    }
                    settings["maps"]["provider"] = json!(provider);
                })
            }
            ("PUT" | "DELETE", "/api/maps/key/arcgis" | "/api/maps/key/azure") => {
                let provider = selection(&network.map_settings()["provider"]);
                let Some(provider) = provider.filter(|provider| path.ends_with(provider.id()))
                else {
                    return fail(409, "El proveedor de mapas cambió.");
                };
                if !network.allowed() {
                    return fail(403, "Activa la red para administrar la clave de mapas.");
                }
                if method == "PUT"
                    && (body.is_empty()
                        || body.len() > 2560
                        || !body.iter().all(u8::is_ascii_graphic))
                {
                    return fail(400, "La clave de mapas no es válida.");
                }
                self.invalidate();
                if method == "PUT" {
                    credentials::write_maps(provider, &credentials::Secret::new(body.to_vec()))
                } else {
                    credentials::delete_maps(provider)
                }
            }
            ("POST", "/api/maps/origin") => {
                let provider = selection(&network.map_settings()["provider"]);
                let confirmation = serde_json::from_slice::<Value>(body).unwrap_or_default();
                if !network.allowed()
                    || confirmation["confirmed"] != true
                    || !provider.is_some_and(|provider| {
                        confirmation["provider"] == provider.id()
                            && credentials::read_maps(provider).ok().flatten().is_some()
                    })
                {
                    return fail(
                        403,
                        "Confirma el origen del proveedor con la red activa y una clave guardada.",
                    );
                }
                self.approved = provider;
                Ok(())
            }
            _ => return fail(405, "Método de mapas no admitido."),
        };
        if change.is_err() {
            return fail(500, "No se pudo actualizar la configuración de mapas.");
        }
        let settings = network.map_settings();
        let provider = selection(&settings["provider"]);
        let has_key = provider
            .and_then(|provider| credentials::read_maps(provider).ok().flatten())
            .is_some();
        ok(json!({
            "provider": provider.map(Provider::id).unwrap_or("offline"),
            "allow_network": network.allowed(),
            "has_key": has_key,
            "state": self.state(network, provider, has_key),
        }))
    }

    fn prepare(&self, network: &NetworkSettings, body: &[u8]) -> Result<Job, Resp> {
        let batch = Batch::parse(body).ok_or_else(|| fail(400, "Lote de teselas no válido."))?;
        let settings = network.map_settings();
        let provider = selection(&settings["provider"]);
        if provider.is_some_and(|provider| batch.provider != provider) {
            return Err(state("cancelado"));
        }
        let key = provider.and_then(|provider| credentials::read_maps(provider).ok().flatten());
        let status = self.state(network, provider, key.is_some());
        if status != "ok" {
            return Err(state(status));
        }
        if self.active.load(Ordering::Acquire) {
            return Err(state("ocupado"));
        }
        let paths = batch.paths();
        let metadata = batch.metadata();
        let mut cache = self.cache.lock().unwrap();
        let attribution = metadata.iter().map(|path| cache.get(path)).collect();
        let tiles: Vec<_> = paths
            .into_iter()
            .map(|path| {
                let cached = cache.get(&path);
                (path, cached)
            })
            .collect();
        drop(cache);
        let missing = tiles.iter().filter(|(_, image)| image.is_none()).count() as u64;
        let day = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 86_400;
        let date = pq_m::iso(&pq_m::Value::Date(day as i64));
        let month = &date[..7];
        let (quota, limit) = batch.provider.quota();
        let count = usage(&settings[quota], month);
        if count >= limit || count.saturating_add(missing) > limit {
            return Err(state("cuota"));
        }
        if missing != 0 {
            // Reserve before any download. A failed or cancelled request still consumes its reservation.
            network
                .write_checked(|settings| {
                    let maps = &mut settings["maps"];
                    let current = usage(&maps[quota], month);
                    if selection(&maps["provider"]) != Some(batch.provider)
                        || current.saturating_add(missing) > limit
                    {
                        return false;
                    }
                    maps[quota] = json!({"month": month, "tiles": current + missing});
                    true
                })
                .map_err(|_| state("fallo"))?
                .then_some(())
                .ok_or_else(|| state("cuota"))?;
        }
        let mut policy = NetworkPolicy::default();
        policy.allow = true;
        policy
            .approve_origin(batch.provider.origin())
            .map_err(|_| state("fallo"))?;
        Ok(Job {
            provider: batch.provider,
            policy,
            key: key.unwrap(),
            cancel: self.cancel.clone(),
            cache: self.cache.clone(),
            tiles,
            metadata,
            attribution,
        })
    }
}

fn usage(quota: &Value, month: &str) -> u64 {
    if quota["month"]
        .as_str()
        .is_some_and(|previous| previous == month)
    {
        quota["tiles"].as_u64().unwrap_or(0)
    } else {
        0
    }
}

struct Job {
    provider: Provider,
    policy: NetworkPolicy,
    key: credentials::Secret,
    cancel: OutboundCancel,
    cache: Arc<Mutex<Cache>>,
    tiles: Vec<(String, Option<Arc<str>>)>,
    metadata: Vec<String>,
    attribution: Vec<Option<Arc<str>>>,
}

fn check(reply: TileReply) -> Result<TileReply, &'static str> {
    match reply.status {
        200 => Ok(reply),
        401 | 403 | 498 | 499 => Err("clave_rechazada"),
        429 => Err("cuota"),
        _ => Err("fallo"),
    }
}

impl Job {
    fn run(mut self) -> Resp {
        let cancelled = self.cancel.flag();
        let result = match self.download() {
            Ok(attribution) => ok(json!({
                "state": "ok", "attribution": &*attribution,
                "tiles": self.tiles.iter().map(|(_, tile)| tile.as_deref()).collect::<Vec<_>>(),
            })),
            Err(status) => state(status),
        };
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return state("cancelado");
        }
        result
    }

    fn download(&mut self) -> Result<Arc<str>, &'static str> {
        if self.attribution.iter().all(Option::is_some)
            && self.tiles.iter().all(|(_, image)| image.is_some())
        {
            return combine_attribution(
                self.attribution.iter().flatten().map(|text| text.as_ref()),
            );
        }
        let remote = TileBatch::new(
            &self.policy,
            self.provider.origin(),
            self.key.expose(),
            &self.cancel,
        )
        .map_err(|_| "fallo")?;
        download(
            self.provider,
            &self.cache,
            self.metadata
                .iter()
                .zip(&self.attribution)
                .map(|(path, text)| (path.as_str(), text.as_ref())),
            &mut self.tiles,
            self.key.expose(),
            &|path, metadata| {
                let reply = if metadata {
                    remote.fetch_metadata(path)
                } else {
                    remote.fetch_tile(path)
                };
                check(reply.map_err(|_| "fallo")?)
            },
        )
    }
}

type Tiles = [(String, Option<Arc<str>>)];

fn attribution_text(provider: Provider, reply: &[u8], key: &[u8]) -> Result<String, &'static str> {
    let metadata: Value = serde_json::from_slice(reply).map_err(|_| "fallo")?;
    let sources = match provider {
        Provider::Arcgis => {
            let text = metadata["copyrightText"].as_str().ok_or("fallo")?.trim();
            if text.is_empty() {
                return Err("fallo");
            }
            format!("Powered by Esri · {text}")
        }
        Provider::Azure => {
            let mut sources = Vec::new();
            for credit in metadata["copyrights"].as_array().ok_or("fallo")? {
                let text = credit.as_str().ok_or("fallo")?.trim();
                // Azure's documented HTML form is an anchor. Only the credit text is displayed.
                let text = if let Some(anchor) = text.strip_prefix("<a ") {
                    anchor
                        .split_once('>')
                        .and_then(|(_, text)| text.strip_suffix("</a>"))
                        .ok_or("fallo")?
                } else {
                    text
                };
                if text.is_empty() || text.contains(['<', '>']) {
                    return Err("fallo");
                }
                let text = text
                    .replace("&copy;", "©")
                    .replace("&#169;", "©")
                    .replace("&amp;", "&");
                sources.push(text);
            }
            sources.join(" · ")
        }
    };
    if sources.is_empty()
        || sources.len() > 2048
        || sources
            .as_bytes()
            .windows(key.len())
            .any(|window| window == key)
    {
        return Err("fallo");
    }
    Ok(sources)
}

fn combine_attribution<'a>(texts: impl Iterator<Item = &'a str>) -> Result<Arc<str>, &'static str> {
    let mut credits = Vec::new();
    for text in texts {
        for credit in text.split(" · ") {
            if !credits.contains(&credit) {
                credits.push(credit);
            }
        }
    }
    let result = credits.join(" · ");
    if result.is_empty() || result.len() > 4096 {
        return Err("fallo");
    }
    Ok(result.into())
}

fn download<'a>(
    provider: Provider,
    cache: &Mutex<Cache>,
    metadata: impl Iterator<Item = (&'a str, Option<&'a Arc<str>>)>,
    tiles: &mut Tiles,
    key: &[u8],
    fetch: &(impl Fn(&str, bool) -> Result<TileReply, &'static str> + Sync),
) -> Result<Arc<str>, &'static str> {
    let mut credits = Vec::<Arc<str>>::new();
    for (path, cached) in metadata {
        let text = match cached {
            Some(text) => text.clone(),
            None => {
                let reply = fetch(path, true)?;
                let text: Arc<str> = attribution_text(provider, &reply.body, key)?.into();
                cache
                    .lock()
                    .unwrap()
                    .put(path.into(), text.clone(), reply.max_age);
                text
            }
        };
        credits.push(text);
    }
    let attribution = combine_attribution(credits.iter().map(|text| text.as_ref()))?;
    thread::scope(|scope| {
        let workers: Vec<_> = tiles
            .chunks_mut(12)
            .map(|chunk| {
                scope.spawn(move || {
                    for (path, image) in chunk.iter_mut().filter(|(_, image)| image.is_none()) {
                        let reply = fetch(path, false)?;
                        let mime = if reply.body.starts_with(b"\x89PNG") {
                            "image/png"
                        } else {
                            "image/jpeg"
                        };
                        let uri: Arc<str> = format!(
                            "data:{mime};base64,{}",
                            base64::engine::general_purpose::STANDARD.encode(&reply.body)
                        )
                        .into();
                        cache
                            .lock()
                            .unwrap()
                            .put(path.clone(), uri.clone(), reply.max_age);
                        *image = Some(uri);
                    }
                    Ok::<(), &'static str>(())
                })
            })
            .collect();
        let mut result = Ok(());
        for worker in workers {
            result = result.and(worker.join().unwrap_or(Err("fallo")));
        }
        result
    })?;
    Ok(attribution)
}

fn state(status: &str) -> Resp {
    ok(json!({"state": status, "tiles": [], "attribution": null}))
}

fn respond(req: tiny_http::Request, resp: Resp) {
    let mut response = tiny_http::Response::from_data(resp.body)
        .with_status_code(resp.status)
        .with_header(tiny_http::Header::from_bytes("Content-Type", resp.ctype).unwrap())
        .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap());
    for (name, value) in crate::serve::SECURITY_HEADERS {
        response = response.with_header(tiny_http::Header::from_bytes(name, value).unwrap());
    }
    let _ = req.respond(response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn bounds_and_arcgis_row_column_order() {
        let batch =
            Batch::parse(br#"{"provider":"arcgis","style":"navigation","z":3,"tiles":[[1,5]]}"#)
                .unwrap();
        assert!(batch.paths()[0].ends_with("/navigation/static/tile/3/5/1"));
        for invalid in [
            json!({"provider":"arcgis","style":"https://example.invalid","z":0,"tiles":[[0,0]]}),
            json!({"provider":"arcgis","style":"navigation","z":20,"tiles":[[0,0]]}),
            json!({"provider":"arcgis","style":"navigation","z":1,"tiles":[[2,0]]}),
            json!({"provider":"arcgis","style":"navigation","z":1,"tiles":[[0,-1]]}),
            json!({"provider":"arcgis","style":"navigation","z":0,"tiles":[]}),
            json!({"provider":"arcgis","style":"navigation","z":0,"tiles":vec![[0,0];49]}),
        ] {
            assert!(Batch::parse(invalid.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn azure_paths_and_attribution_cover_wrapped_tiles() {
        let batch = Batch::parse(
            br#"{"provider":"azure","style":"navigation","z":2,"tiles":[[3,1],[0,1]]}"#,
        )
        .unwrap();
        assert_eq!(batch.paths()[0], "/map/tile?api-version=2024-04-01&tilesetId=microsoft.base.road&zoom=2&x=3&y=1&tileSize=256");
        let metadata = batch.metadata();
        assert_eq!(metadata.len(), 2);
        assert!(metadata[0].ends_with("bounds=-180.000000,0.000000,-90.000000,66.513260"));
        assert!(metadata[1].ends_with("bounds=90.000000,0.000000,180.000000,66.513260"));
        assert_eq!(Provider::Azure.quota(), ("azure_quota", 60_000));
        assert_ne!(Provider::Arcgis.quota().0, Provider::Azure.quota().0);
        let credit = br#"{"copyrights":["<a href=\"https://example.invalid\">&copy; TomTom</a>","Microsoft"]}"#;
        assert_eq!(
            attribution_text(Provider::Azure, credit, b"fixture"),
            Ok("© TomTom · Microsoft".into())
        );
        assert_eq!(
            attribution_text(Provider::Azure, br#"{"copyrights":[]}"#, b"fixture"),
            Err("fallo")
        );
        assert_eq!(
            attribution_text(
                Provider::Azure,
                br#"{"copyrights":["\u0066ixture"]}"#,
                b"fixture"
            ),
            Err("fallo")
        );
    }

    #[test]
    fn monthly_usage_and_cache_invalidation() {
        let (_, limit) = Provider::Arcgis.quota();
        let quota = json!({"month":"2026-12","tiles":limit});
        assert_eq!(usage(&quota, "2026-12"), limit);
        assert_eq!(usage(&quota, "2027-01"), 0);
        assert_eq!(usage(&quota, "2026-11"), 0);
        let mut maps = Maps::default();
        let previous = maps.cancel.flag();
        let mut cache = maps.cache.lock().unwrap();
        cache.put("live".into(), "tile".into(), Some(Duration::from_secs(10)));
        cache.put("expired".into(), "tile".into(), Some(Duration::ZERO));
        cache.put("no-store".into(), "tile".into(), None);
        assert!(cache.get("live").is_some());
        assert!(cache.get("expired").is_none());
        assert!(cache.get("no-store").is_none());
        drop(cache);
        maps.invalidate();
        assert!(previous.load(Ordering::Acquire));
        assert!(maps.cache.lock().unwrap().get("live").is_none());
    }

    #[test]
    fn simulated_provider_requires_attribution_and_propagates_tile_failure() {
        let cache = Mutex::new(Cache::default());
        let hits = AtomicUsize::new(0);
        let mut tiles = [("first".into(), None), ("second".into(), None)];
        let metadata = |body: &[u8]| {
            Ok(TileReply {
                status: 200,
                body: body.to_vec(),
                max_age: None,
            })
        };
        let result = download(
            Provider::Arcgis,
            &cache,
            std::iter::once(("meta", None)),
            &mut tiles,
            b"sentinel",
            &|_, is_metadata| {
                assert!(is_metadata);
                metadata(br#"{"copyrightText":"\u0073entinel"}"#)
            },
        );
        assert_eq!(result.err(), Some("fallo"));
        let result = download(
            Provider::Arcgis,
            &cache,
            std::iter::once(("meta", None)),
            &mut tiles,
            b"sentinel",
            &|path, is_metadata| {
                if is_metadata {
                    return metadata(br#"{"copyrightText":"Esri data sources"}"#);
                }
                hits.fetch_add(1, Ordering::Relaxed);
                if path == "second" {
                    return Err("cuota");
                }
                Ok(TileReply {
                    status: 200,
                    body: b"\x89PNG\r\n\x1a\n".to_vec(),
                    max_age: None,
                })
            },
        );
        assert_eq!(result.err(), Some("cuota"));
        assert_eq!(hits.load(Ordering::Relaxed), 2);
        assert!(cache.lock().unwrap().get("first").is_none());
    }
}
