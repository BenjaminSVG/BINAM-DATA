#[test]
fn permiso_de_versiones_independiente_del_permiso_de_informes() {
    NetworkSettings::prueba_permiso_independiente();
}

fn network_response(status: u16, payload: serde_json::Value) -> crate::Resp {
    crate::Resp {
        status,
        ctype: "application/json; charset=utf-8",
        body: payload.to_string().into_bytes(),
    }
}

pub(crate) struct NetworkSettings {
    path: Option<std::path::PathBuf>,
    pub(crate) policy: pq_m::NetworkPolicy,
    pub(crate) ai: crate::ai::Settings,
    /// SQL origins (`tds://host:port`) approved in this session; mirrors the policy, which does not expose its set.
    sql_approved: std::collections::BTreeSet<String>,
}

impl NetworkSettings {
    pub(crate) fn load() -> Self {
        Self::from_path(Self::settings_path())
    }

    fn settings_path() -> Option<std::path::PathBuf> {
        std::env::var_os("APPDATA").map(|dir| {
            std::path::PathBuf::from(dir)
                .join("Binam Data")
                .join("settings.json")
        })
    }

    /// Permiso del usuario para que el conector MCP guarde archivos con datos sensibles. Desactivado por defecto; se
    /// lee en cada guardado de `settings.json`, que ninguna herramienta MCP puede escribir.
    pub(crate) fn mcp_save_sensitive() -> bool {
        Self::settings_path().is_some_and(|p| Self::read(&p)["mcp_save_sensitive"] == true)
    }

    /// Permiso del usuario para que el conector MCP sustituya archivos que no creó. Desactivado por defecto.
    pub(crate) fn mcp_replace_files() -> bool {
        Self::settings_path().is_some_and(|p| Self::read(&p)["mcp_replace_files"] == true)
    }

    fn mcp_route(&self, guard: bool, method: &str, body: &[u8]) -> crate::Resp {
        use serde_json::json;
        if !guard {
            return network_response(403, json!({"error": "Ajuste disponible solo en el servidor local."}));
        }
        let allowed = |key: &str| self.path.as_deref().is_some_and(|p| Self::read(p)[key] == true);
        match method {
            "GET" => network_response(200, json!({"save_sensitive": allowed("mcp_save_sensitive"), "replace_files": allowed("mcp_replace_files")})),
            "POST" => {
                let request: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
                let (field, key) = if request["replace_files"].is_boolean() {
                    ("replace_files", "mcp_replace_files")
                } else {
                    ("save_sensitive", "mcp_save_sensitive")
                };
                match request[field].as_bool() {
                    Some(true) if request["confirmed"].as_bool() != Some(true) => {
                        network_response(403, json!({"error": "Se requiere confirmación."}))
                    }
                    Some(allow) => match self.write(|settings| settings[key] = json!(allow)) {
                        Ok(()) => network_response(200, json!({(field): allow})),
                        Err(_) => network_response(500, json!({"error": "No se pudo guardar el ajuste."})),
                    },
                    None => network_response(400, json!({"error": "Indica un valor booleano."})),
                }
            }
            _ => network_response(405, json!({"error": "Método no admitido."})),
        }
    }

    pub(crate) fn load_scripts() -> pq_m::lib_script::ScriptPolicy {
        Self::scripts_at(Self::settings_path().as_deref())
    }

    pub(crate) fn read_scripts(&self) -> pq_m::lib_script::ScriptPolicy {
        Self::scripts_at(self.path.as_deref())
    }

    pub(crate) fn custom_visual_settings(&self) -> serde_json::Value {
        self.path.as_deref().map(|p| Self::read(p)["customVisuals"].clone()).unwrap_or_default()
    }

    fn scripts_at(path: Option<&std::path::Path>) -> pq_m::lib_script::ScriptPolicy {
        path.map(|p| crate::scripting::read(&Self::read(p)["scripting"])).unwrap_or_default()
    }

    pub(crate) fn from_path(path: Option<std::path::PathBuf>) -> Self {
        let mut policy = pq_m::NetworkPolicy::default();
        let mut ai = crate::ai::Settings::default();
        if let Some(path) = &path {
            let settings = Self::read(path);
            policy.allow = settings["network_settings_version"].as_str()
                == Some(env!("CARGO_PKG_VERSION"))
                && settings["allow_network"].as_bool() == Some(true);
            ai = ai.updated(&settings["ai"]).unwrap_or_default();
        }
        Self { path, policy, ai, sql_approved: Default::default() }
    }

    fn read(path: &std::path::Path) -> serde_json::Value {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}))
    }

    #[cfg(windows)]
    pub(crate) fn map_settings(&self) -> serde_json::Value {
        self.path.as_deref().map(|path| Self::read(path)["maps"].clone()).unwrap_or_default()
    }

    fn save(&mut self, allow: bool) -> std::io::Result<()> {
        self.write(|settings| {
            settings["allow_network"] = serde_json::json!(allow);
            settings["network_settings_version"] = serde_json::json!(env!("CARGO_PKG_VERSION"));
        })?;
        if !allow {
            self.policy = pq_m::NetworkPolicy::default();
            self.sql_approved.clear();
        }
        self.policy.allow = allow;
        Ok(())
    }

    /// Carpeta propia para el inicio de sesión de un programa de IA, junto a `settings.json`.
    pub(crate) fn ai_home(&self, program: &str) -> Option<std::path::PathBuf> {
        Some(self.path.as_deref()?.parent()?.join("ai-cli").join(program))
    }

    pub(crate) fn save_ai(&mut self, ai: crate::ai::Settings) -> std::io::Result<()> {
        self.write(|settings| settings["ai"] = ai.public_settings())?;
        self.ai = ai;
        Ok(())
    }

    pub(crate) fn allowed(&self) -> bool {
        self.policy.allow && !pq_m::network_forced_off()
    }

    pub(crate) fn update_preferences(&self) -> (Option<bool>, &'static str) {
        let settings = self.path.as_deref().map(Self::read).unwrap_or_default();
        let updates = &settings["updates"];
        let permiso = updates["check"].as_bool();
        let modo = match updates["mode"].as_str() {
            Some("automaticas") => "automaticas",
            Some("desactivadas") => "desactivadas",
            _ if permiso == Some(false) && updates["mode"].is_null() => "desactivadas",
            _ => "avisar",
        };
        (permiso, modo)
    }

    #[cfg(test)]
    fn prueba_permiso_independiente() {
        use serde_json::json;
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!("binam-permiso-{:032x}", u128::from_be_bytes(nonce)));
        let archivo = dir.join("settings.json");
        let red = Self::from_path(Some(archivo.clone()));
        red.write(|settings| settings["allow_network"] = json!(false)).unwrap();
        assert_eq!(red.update_preferences(), (None, "avisar"));
        red.update_permission(false, None).unwrap();
        assert_eq!(red.update_preferences(), (Some(false), "desactivadas"));
        red.update_permission(true, Some("automaticas")).unwrap();
        assert_eq!(red.update_preferences(), (Some(true), "automaticas"));
        red.update_mode("desactivadas").unwrap();
        assert_eq!(Self::from_path(red.settings_file()).update_preferences(), (Some(true), "desactivadas"));
        red.update_mode("avisar").unwrap();
        assert_eq!(red.update_preferences(), (Some(true), "avisar"));
        assert_eq!(Self::read(&archivo)["allow_network"], false);
        assert_eq!(red.update_seen(), None);
        red.record_update("0.1.2").unwrap();
        assert_eq!(Self::from_path(red.settings_file()).update_seen().as_deref(), Some("0.1.2"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    pub(crate) fn update_omitted(&self) -> Option<String> {
        self.path.as_deref().and_then(|p| Self::read(p)["updates"]["omitted"].as_str().map(str::to_owned))
    }

    pub(crate) fn omit_update(&self, version: &str) -> std::io::Result<()> {
        self.write(|settings| {
            if !settings["updates"].is_object() { settings["updates"] = serde_json::json!({}); }
            settings["updates"]["omitted"] = serde_json::json!(version);
        })
    }

    pub(crate) fn settings_file(&self) -> Option<std::path::PathBuf> {
        self.path.clone()
    }

    /// Versión más alta que este equipo verificó: un manifiesto anterior a ella es una reemisión.
    pub(crate) fn update_seen(&self) -> Option<String> {
        self.path.as_deref().and_then(|p| Self::read(p)["updates"]["seen"].as_str().map(str::to_owned))
    }

    pub(crate) fn record_update(&self, version: &str) -> std::io::Result<()> {
        self.write(|settings| {
            if !settings["updates"].is_object() { settings["updates"] = serde_json::json!({}); }
            settings["updates"]["seen"] = serde_json::json!(version);
        })
    }

    pub(crate) fn update_permission(&self, allow: bool, mode: Option<&str>) -> std::io::Result<()> {
        self.write(|settings| {
            if !settings["updates"].is_object() { settings["updates"] = serde_json::json!({}); }
            let updates = &mut settings["updates"];
            updates["check"] = serde_json::json!(allow);
            updates["mode"] = serde_json::json!(if allow { mode.unwrap_or("avisar") } else { "desactivadas" });
        })
    }

    pub(crate) fn update_mode(&self, mode: &str) -> std::io::Result<()> {
        self.write(|settings| {
            if !settings["updates"].is_object() { settings["updates"] = serde_json::json!({}); }
            settings["updates"]["mode"] = serde_json::json!(mode);
        })
    }

    pub(crate) fn write(&self, update: impl FnOnce(&mut serde_json::Value)) -> std::io::Result<()> {
        self.write_checked(|settings| {
            update(settings);
            true
        })
        .map(|_| ())
    }

    pub(crate) fn write_checked(
        &self,
        update: impl FnOnce(&mut serde_json::Value) -> bool,
    ) -> std::io::Result<bool> {
        use std::io::Write;
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| std::io::Error::other("APPDATA no está disponible"))?;
        std::fs::create_dir_all(path.parent().expect("settings directory"))?;
        // Serialize settings updates across local instances sharing the same quota.
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_file_name("settings.lock"))?;
        lock.lock()?;
        let mut settings = Self::read(path);
        if !update(&mut settings) {
            return Ok(false);
        }
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce)
            .map_err(|_| std::io::Error::other("No se pudo generar el nombre temporal"))?;
        let staged =
            path.with_file_name(format!("settings-{:032x}.tmp", u128::from_ne_bytes(nonce)));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&staged)?;
        let result = file
            .write_all(settings.to_string().as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = result.and_then(|()| std::fs::rename(&staged, path)) {
            let _ = std::fs::remove_file(staged);
            return Err(error);
        }
        Ok(true)
    }

    /// `/api/network/image` {url}: an external picture of the report as a data URI. The page itself never contacts
    /// other hosts (CSP); the request obeys the network switch and the approved origins, and never carries report data.
    fn image_route(&self, guard: bool, method: &str, body: &[u8]) -> crate::Resp {
        use serde_json::json;
        if !guard {
            return network_response(403, json!({"error": "Imágenes externas disponibles solo en el servidor local."}));
        }
        if method != "POST" {
            return network_response(405, json!({"error": "Método no admitido."}));
        }
        let request = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
        let Some(url) = request["url"].as_str().filter(|url| url.starts_with("https://")) else {
            return network_response(400, json!({"error": "Indica una dirección https."}));
        };
        match pq_m::fetch_image(&self.policy, url) {
            Ok((mime, bytes)) => network_response(200, json!({"src": format!("data:{mime};base64,{}", pq_m::base64(&bytes))})),
            Err(_) => network_response(200, json!({"src": null})),
        }
    }

    /// `/api/network/credentials`: PUT saves, DELETE removes, GET lists origins and users (never a password).
    /// Everything needs the local server, the network switch on and, to write or delete, the origin approved.
    /// Nothing here touches settings.json; secrets live only in the Windows credential store.
    #[cfg(windows)]
    fn credentials_route(&mut self, guard: bool, method: &str, body: &[u8]) -> crate::Resp {
        use serde_json::json;
        use zeroize::Zeroize;
        if !guard {
            return network_response(403, json!({"error": "Credenciales disponibles solo en el servidor local."}));
        }
        if !self.allowed() {
            return network_response(403, json!({"error": "Activa «Permitir conexiones de red» para gestionar credenciales."}));
        }
        let listing = || match crate::network_credentials::list_sql() {
            Ok(list) => network_response(200, json!({
                "credentials": list.iter().map(|(origin, user)| json!({"origin": origin, "user": user})).collect::<Vec<_>>(),
                "approved": self.sql_approved.iter().collect::<Vec<_>>(),
                "challenges": self.policy.web_challenges().iter().map(|c| json!({"id": c.id, "origin": c.origin, "api_key": c.api_key})).collect::<Vec<_>>(),
            })),
            Err(_) => network_response(500, json!({"error": "No se pudo leer el almacén de credenciales."})),
        };
        if method == "GET" {
            return listing();
        }
        if method != "PUT" && method != "DELETE" {
            return network_response(405, json!({"error": "Método no admitido."}));
        }
        // Move the strings out of the parsed value so the password lives in a single buffer that is wiped below.
        let mut parsed = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
        let mut take = |key: &str| match parsed[key].take() {
            serde_json::Value::String(text) => text,
            _ => String::new(),
        };
        let mut request = (take("server"), take("user"), take("password"));
        let challenge = parsed["challenge"].as_u64();
        let server = request.0.trim();
        if let Some(origin) = server.strip_prefix("apikey:").filter(|_| method == "DELETE") {
            return match crate::network_credentials::delete_api_key(origin) {
                Ok(()) => network_response(200, json!({"removed": true})),
                Err(_) => network_response(500, json!({"error": "No se pudo borrar la credencial."})),
            };
        }
        let api_key = self.policy.web_challenges().into_iter().find(|c| Some(c.id) == challenge && c.api_key);
        let web = server.starts_with("https://") || server.starts_with("http://");
        let origin = if web {
            pq_m::web_origin(server).ok()
        } else {
            pq_m::sql_origin(server.strip_prefix("tds://").unwrap_or(server)).ok()
        };
        if let Some(path) = server.strip_prefix("odbc:").filter(|_| method == "DELETE") {
            let done = crate::network_credentials::delete_odbc(path);
            pq_m::odbc_forget(Some(path));
            return match done {
                Ok(()) => network_response(200, json!({"removed": true})),
                Err(_) => network_response(500, json!({"error": "No se pudo borrar la credencial."})),
            };
        }
        let response = match origin {
            None => network_response(400, json!({"error": "Servidor SQL inválido."})),
            // a web password is only saved in answer to a real 401 of that origin, never to an error text written by a query
            Some(origin) if web && method == "PUT" && !self.policy.web_challenges().iter().any(|c| Some(c.id) == challenge && c.origin == origin) => {
                network_response(403, json!({"error": "Este servidor no ha pedido credenciales. Vuelve a ejecutar la consulta."}))
            }
            Some(origin) if !web && !self.sql_approved.contains(&origin) => {
                network_response(403, json!({"error": "Aprueba primero el origen de red de este servidor."}))
            }
            Some(origin) if method == "DELETE" => match crate::network_credentials::delete_sql(&origin) {
                Ok(()) => network_response(200, json!({"removed": true})),
                Err(_) => network_response(500, json!({"error": "No se pudo borrar la credencial."})),
            },
            Some(origin) => match match &api_key {
                Some(c) if c.origin == origin => crate::network_credentials::write_api_key(&origin, &request.2),
                _ => crate::network_credentials::write_sql(&origin, &request.1, &request.2),
            } {
                Ok(()) => {
                    if let Some(c) = self.policy.web_challenges().into_iter().find(|c| Some(c.id) == challenge && c.origin == origin) {
                        self.policy.grant_web_credential(&c.origin, &c.prefix);
                    }
                    network_response(200, json!({"saved": true, "origin": origin}))
                }
                Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                    network_response(400, json!({"error": "Usuario o contraseña inválidos (hasta 128 caracteres)."}))
                }
                Err(_) => network_response(500, json!({"error": "No se pudo guardar la credencial."})),
            },
        };
        request.2.zeroize();
        request.1.zeroize();
        response
    }

    #[cfg(not(windows))]
    fn credentials_route(&mut self, _guard: bool, _method: &str, _body: &[u8]) -> crate::Resp {
        network_response(501, serde_json::json!({"error": "Almacén de credenciales no disponible en este sistema."}))
    }

    pub(crate) fn route(
        &mut self,
        guard: bool,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Option<crate::Resp> {
        use serde_json::{json, Value};
        if matches!(path, crate::scripting::SETTINGS | crate::scripting::DETECT) {
            return Some(crate::scripting::route(self, guard, method, path, body));
        }
        if path == "/api/network/credentials" {
            return Some(self.credentials_route(guard, method, body));
        }
        if path == "/api/settings/mcp" {
            return Some(self.mcp_route(guard, method, body));
        }
        if path == "/api/network/image" {
            return Some(self.image_route(guard, method, body));
        }
        if !matches!(
            path,
            "/api/settings/network" | "/api/settings/network/origin"
        ) {
            return None;
        }
        if !guard {
            return Some(network_response(
                403,
                json!({"error": "Ajuste disponible solo en el servidor local."}),
            ));
        }
        let forced_off = pq_m::network_forced_off();
        if method == "GET" && path == "/api/settings/network" {
            return Some(network_response(
                200,
                json!({
                    "allow_network": self.policy.allow && !forced_off,
                    "forced_off": forced_off,
                    "blocked_attempts": pq_m::blocked_network_attempts(),
                    "pending_origins": self.policy.pending_origins(),
                }),
            ));
        }
        if method != "POST" {
            return Some(network_response(
                405,
                json!({"error": "Método no admitido."}),
            ));
        }
        let Ok(request) = serde_json::from_slice::<Value>(body) else {
            return Some(network_response(400, json!({"error": "JSON inválido."})));
        };
        let confirmed = request["confirmed"].as_bool() == Some(true);
        let response = if path.ends_with("/origin") {
            match request["origin"].as_str() {
                Some(origin) if confirmed && self.policy.allow && !forced_off => {
                    let approved = if origin.starts_with("odbc:") {
                        self.policy.approve_odbc_origin(origin, request["confirmed_local"].as_bool() == Some(true))
                    } else if origin.starts_with("tds://") {
                        self.policy.approve_sql_origin(
                            origin,
                            request["confirmed_local"].as_bool() == Some(true),
                        )
                    } else {
                        if request["confirmed_local"].as_bool() == Some(true) {
                            self.policy.approve_internal_origin(origin)
                        } else {
                            self.policy.approve_origin(origin)
                        }
                    };
                    match approved {
                        Ok(()) => {
                            if let Some(canonical) = origin.strip_prefix("tds://").and_then(|server| pq_m::sql_origin(server).ok()) {
                                self.sql_approved.insert(canonical);
                            }
                            network_response(200, json!({"approved": true}))
                        }
                        Err(_) => network_response(400, json!({"error": "Origen de red inválido."})),
                    }
                }
                _ => network_response(
                    403,
                    json!({"error": "Confirma el origen con la red habilitada."}),
                ),
            }
        } else {
            match request["allow_network"].as_bool() {
                Some(true) if forced_off || !confirmed => network_response(
                    403,
                    json!({"error": "Se requiere confirmación y el administrador debe permitir la red."}),
                ),
                Some(allow) => match self.save(allow) {
                    Ok(()) => network_response(200, json!({"allow_network": allow})),
                    Err(_) => network_response(
                        500,
                        json!({"error": "No se pudo guardar el ajuste de red."}),
                    ),
                },
                None => network_response(
                    400,
                    json!({"error": "Indica un valor booleano para permitir red."}),
                ),
            }
        };
        Some(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn setting_persists_only_for_current_version_and_preserves_other_keys() {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "binam-settings-{:032x}",
            u128::from_ne_bytes(nonce)
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("settings.json"));
                let _ = std::fs::remove_file(self.0.join("settings.lock"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(dir);
        let load = || NetworkSettings::from_path(Some(path.clone()));
        assert!(!load().policy.allow);
        std::fs::write(
            &path,
            json!({"allow_network": true, "network_settings_version": "old", "other": 42})
                .to_string(),
        )
        .unwrap();
        let mut settings = load();
        assert!(!settings.policy.allow);
        settings.save(true).unwrap();
        settings
            .policy
            .approve_origin("https://example.invalid")
            .unwrap();
        assert!(load().policy.allow);
        assert_eq!(
            NetworkSettings::read(&path),
            json!({"allow_network": true, "network_settings_version": env!("CARGO_PKG_VERSION"), "other": 42})
        );
        settings.save(false).unwrap();
        assert!(!load().policy.allow);
    }
}
