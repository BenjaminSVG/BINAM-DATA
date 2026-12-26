use crate::{fail, network::NetworkSettings, ok, version_nueva as vn, Resp};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[cfg(not(feature = "prueba-actualizador"))]
const INSTALADA: &str = env!("CARGO_PKG_VERSION");
#[cfg(feature = "prueba-actualizador")]
const INSTALADA: &str = env!(
    "BINAM_VERSION_PRUEBA",
    "Define BINAM_VERSION_PRUEBA al compilar."
);
pub const DESCARGAS: &str = "https://github.com/BenjaminSVG/BINAM-DATA/releases/latest";

#[derive(Default)]
pub(crate) struct Actualizador {
    trabajo: Arc<Mutex<Trabajo>>,
}

#[derive(Default)]
struct Trabajo {
    fase: &'static str,
    error: Option<&'static str>,
    error_busqueda: Option<&'static str>,
    porcentaje: usize,
    disponible: Option<vn::Manifiesto>,
    instalador: Option<PathBuf>,
}

fn permitido(permiso: Option<bool>, sin_red: bool) -> bool {
    permiso == Some(true) && !sin_red
}

fn guardar(bytes: &[u8], setup: &vn::Setup) -> Result<PathBuf, &'static str> {
    vn::verificar_setup(bytes, setup)?;
    let base = std::env::var_os("LOCALAPPDATA").ok_or("No se encontró LOCALAPPDATA.")?;
    let base = PathBuf::from(base).join("Binam Data").join("actualizador");
    fs::create_dir_all(&base).map_err(|_| "No se pudo preparar la descarga.")?;
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|_| "No se pudo preparar la descarga.")?;
    let carpeta = base.join(format!("{:032x}", u128::from_be_bytes(nonce)));
    fs::create_dir(&carpeta).map_err(|_| "No se pudo preparar la descarga.")?;
    let path = carpeta.join("BinamData-Setup.exe");
    let resultado = (|| {
        let mut archivo = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        archivo.write_all(bytes)?;
        archivo.sync_all()
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&carpeta);
        return Err("No se pudo guardar el instalador.");
    }
    Ok(path)
}

/// El directorio de trabajo es la carpeta recién creada de la descarga. Heredar el de la aplicación, que al abrir
/// un informe con doble clic es la carpeta del informe, la metería en la búsqueda de DLL del instalador.
#[cfg(any(windows, test))]
fn comando_instalador(ruta: &std::path::Path, pid: u32, id: &str) -> std::process::Command {
    let mut comando = std::process::Command::new(ruta);
    comando.current_dir(ruta.parent().unwrap_or(ruta)).args([
        "/S",
        &format!("/ACTUALIZAR={pid}"),
        &format!("/RECUPERAR={id}"),
    ]);
    comando
}

fn comprobar_manifiesto(
    bytes: &[u8],
    claves: &[[u8; 32]],
    instalada: &str,
    ajustes: &NetworkSettings,
) -> Result<Option<vn::Manifiesto>, &'static str> {
    let manifiesto = vn::verificar_desde(bytes, claves, instalada, ajustes.update_seen().as_deref())?;
    if let Some(manifiesto) = &manifiesto {
        // sin ajustes escribibles se pierde la memoria, no la actualización
        let _ = ajustes.record_update(&manifiesto.version);
    }
    Ok(manifiesto)
}

#[cfg(any(windows, test))]
fn lanzar(
    comando: &mut std::process::Command,
    descartar: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    comando.spawn().map(|_| ()).inspect_err(|_| {
        let _ = descartar();
    })
}

impl Actualizador {
    #[cfg(windows)]
    pub(crate) fn instalar(
        &self,
        app: &mut crate::App,
        interfaz: Value,
        documento: Option<crate::recuperacion::Archivo>,
    ) -> Result<String, String> {
        use std::os::windows::fs::OpenOptionsExt;
        if !vn::instalacion_automatica() {
            return Err("Esta instalación requiere una descarga manual.".into());
        }
        let (ruta, setup) = self.instalador().ok_or("Primero descarga el instalador.")?;
        let archivo = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&ruta)
            .map_err(|_| "No se pudo abrir el instalador verificado.")?;
        vn::verificar_setup(&archivo, &setup)?;
        let id = crate::recuperacion::guardar(app, interfaz, documento)
            .map_err(|e| format!("No se pudo guardar la recuperación: {e}"))?;
        let mut comando = comando_instalador(&ruta, std::process::id(), &id);
        lanzar(&mut comando, || crate::recuperacion::descartar(&id))
            .map_err(|e| format!("Windows no pudo iniciar el instalador: {e}"))?;
        // NSIS vuelve a abrir su propio archivo para extraer los datos: el descriptor sigue abierto hasta que
        // termine este proceso para que nadie pueda sustituirlo mientras tanto.
        std::mem::forget(archivo);
        // un segundo aviso no lanza otro instalador sobre la misma carpeta
        self.trabajo.lock().unwrap().instalador = None;
        Ok(id)
    }

    pub(crate) fn instalador(&self) -> Option<(PathBuf, vn::Setup)> {
        let trabajo = self.trabajo.lock().unwrap();
        if trabajo.fase != "listo" {
            return None;
        }
        Some((
            trabajo.instalador.clone()?,
            trabajo.disponible.as_ref()?.setup.clone(),
        ))
    }

    pub(crate) fn route(
        &self,
        network: &NetworkSettings,
        method: &str,
        path: &str,
        bytes: &[u8],
    ) -> Resp {
        let datos: Value = serde_json::from_slice(bytes).unwrap_or_default();
        let mut trabajo = self.trabajo.lock().unwrap();
        let sin_red = std::env::var_os("BINAM_NO_NETWORK").as_deref() == Some("1".as_ref());
        let (permiso, modo) = network.update_preferences();
        let modo_pedido = datos["modo"].as_str().filter(|modo| matches!(*modo, "desactivadas" | "avisar" | "automaticas"));
        let auto = vn::instalacion_automatica();
        match (method, path) {
            ("GET", "/api/version/estado") => ok(json!({
                "permiso": permiso, "modo": modo, "sinRed": sin_red, "fase": trabajo.fase,
                "errorBusqueda": trabajo.error_busqueda, "porcentaje": trabajo.porcentaje,
                "error": trabajo.error, "disponible": trabajo.disponible,
                "automatica": auto, "descargas": DESCARGAS, "omitida": network.update_omitted(),
                "canal": if cfg!(feature = "prueba-actualizador") { "ACTUALIZADOR-DE-PRUEBA" } else { "normal" },
            })),
            ("POST", "/api/version/permiso") => match datos["check"].as_bool() {
                Some(valor) => match network.update_permission(valor, modo_pedido) {
                    Ok(()) => ok(json!({"permiso": valor})),
                    Err(_) => fail(500, "No se pudo guardar el permiso."),
                },
                None => fail(400, "Indica si quieres buscar versiones."),
            },
            ("POST", "/api/version/modo") => match modo_pedido {
                Some(nuevo) if nuevo == "desactivadas" || permiso == Some(true) => {
                    match network.update_mode(nuevo) {
                        Ok(()) => ok(json!({})),
                        Err(_) => fail(500, "No se pudo guardar el modo de actualización."),
                    }
                }
                Some(_) => fail(403, "Primero autoriza la búsqueda de versiones."),
                None => fail(400, "El modo de actualización no es válido."),
            },
            ("POST", "/api/version/omitir") => match trabajo.disponible.as_ref() {
                Some(m) if datos["version"].as_str() == Some(m.version.as_str()) => {
                    match network.omit_update(&m.version) {
                        Ok(()) => ok(json!({})),
                        Err(_) => fail(500, "No se pudo omitir la versión."),
                    }
                }
                _ => fail(409, "La versión ya no está disponible."),
            },
            ("POST", "/api/version/buscar" | "/api/version/descargar") => {
                if !permitido(permiso, sin_red) || modo == "desactivadas" {
                    return fail(403, "La búsqueda de versiones está desactivada.");
                }
                // buscar a mano vuelve a ofrecer la versión cuyo aviso se cerró
                if datos["manual"] == true && network.omit_update("").is_err() {
                    return fail(500, "No se pudo volver a mostrar el aviso.");
                }
                if matches!(trabajo.fase, "buscando" | "descargando") {
                    return ok(json!({"fase": trabajo.fase}));
                }
                let descarga = path.ends_with("/descargar");
                let manifiesto = if descarga {
                    if !auto {
                        return fail(403, "Descarga el instalador desde la página de versiones.");
                    }
                    if trabajo.instalador.is_some() {
                        return ok(json!({"fase": "listo"}));
                    }
                    match trabajo.disponible.clone() {
                        Some(manifiesto) => Some(manifiesto),
                        None => return fail(409, "Busca primero una versión nueva."),
                    }
                } else {
                    trabajo.error_busqueda = None;
                    None
                };
                let fase_anterior = trabajo.fase;
                if descarga {
                    trabajo.error = None;
                    trabajo.porcentaje = 0;
                }
                trabajo.fase = if descarga { "descargando" } else { "buscando" };
                let estado = self.trabajo.clone();
                let ajustes = network.settings_file();
                let hilo = std::thread::Builder::new()
                    .name("binam-version".into())
                    .spawn(move || {
                        if let Some(manifiesto) = manifiesto {
                            let tamano = manifiesto.setup.tamano as usize;
                            let resultado = pq_m::fetch_release(
                                vn::version(&manifiesto.version),
                                tamano,
                                |bytes| {
                                    estado.lock().unwrap().porcentaje = (100 * bytes as u64 / tamano as u64).min(99) as usize;
                                },
                            )
                            .map_err(|_| "No se pudo descargar el instalador.")
                            .and_then(|bytes| guardar(&bytes, &manifiesto.setup));
                            let mut trabajo = estado.lock().unwrap();
                            match resultado {
                                Ok(path) => {
                                    trabajo.instalador = Some(path);
                                    trabajo.fase = "listo";
                                    trabajo.porcentaje = 100;
                                }
                                Err(error) => {
                                    trabajo.error = Some(error);
                                    trabajo.fase = "error";
                                }
                            }
                        } else {
                            let resultado = pq_m::fetch_release(None, vn::MAX_SOBRE, |_| {})
                                .map_err(|_| "No se pudo buscar una versión nueva.")
                                .and_then(|bytes| {
                                    comprobar_manifiesto(&bytes, vn::CLAVES_PUBLICAS, INSTALADA, &NetworkSettings::from_path(ajustes))
                                });
                            let mut trabajo = estado.lock().unwrap();
                            match resultado {
                                Ok(manifiesto) => {
                                    let mismo_setup = manifiesto.as_ref().zip(trabajo.disponible.as_ref())
                                        .is_some_and(|(nuevo, anterior)| nuevo.version == anterior.version
                                            && nuevo.setup.tamano == anterior.setup.tamano
                                            && nuevo.setup.sha256 == anterior.setup.sha256);
                                    if !mismo_setup {
                                        if let Some(path) = trabajo.instalador.take() {
                                            let _ = fs::remove_file(&path);
                                            if let Some(carpeta) = path.parent() {
                                                let _ = fs::remove_dir(carpeta);
                                            }
                                        }
                                    }
                                    trabajo.error = None;
                                    trabajo.fase = if trabajo.instalador.is_some() {
                                        "listo"
                                    } else if manifiesto.is_some() {
                                        "disponible"
                                    } else {
                                        "actual"
                                    };
                                    trabajo.disponible = manifiesto;
                                }
                                Err(error) => {
                                    trabajo.fase = fase_anterior;
                                    trabajo.error_busqueda = Some(error);
                                }
                            }
                        }
                    });
                if hilo.is_err() {
                    trabajo.fase = "error";
                    trabajo.error = Some("No se pudo iniciar la búsqueda.");
                }
                ok(json!({"fase": trabajo.fase}))
            }
            _ => fail(404, "Operación de versiones desconocida."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_falla_el_instalador_descarta_la_copia() {
        let copia = std::env::temp_dir().join(format!("binam-lanzar-{}", crate::pbip::temp_stamp()));
        fs::create_dir(&copia).unwrap();
        let mut comando = std::process::Command::new(copia.join("no-existe.exe"));
        let resultado = lanzar(&mut comando, || fs::remove_dir_all(&copia));
        assert!(resultado.is_err());
        assert!(!copia.exists());
    }

    #[test]
    fn el_instalador_no_hereda_la_carpeta_del_informe() {
        let carpeta = std::env::temp_dir().join("0123456789abcdef0123456789abcdef");
        let ruta = carpeta.join("BinamData-Setup.exe");
        let comando = comando_instalador(&ruta, 42, "ffffffffffffffffffffffffffffffff");
        assert_eq!(comando.get_current_dir(), Some(carpeta.as_path()));
        assert_eq!(comando.get_program(), ruta.as_os_str());
        assert_eq!(
            comando.get_args().collect::<Vec<_>>(),
            ["/S", "/ACTUALIZAR=42", "/RECUPERAR=ffffffffffffffffffffffffffffffff"]
        );
    }

    #[test]
    fn una_reemision_firmada_de_la_version_vieja_se_detecta() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let clave = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let publica: [u8; 32] = clave.public_key().as_ref().try_into().unwrap();
        let sobre = |version: &str| {
            let contenido = serde_json::to_vec(&vn::Manifiesto {
                esquema: 1,
                producto: "binam-data".into(),
                version: version.into(),
                setup: vn::medir_setup(&b"instalador"[..]).unwrap(),
                notas: String::new(),
            })
            .unwrap();
            serde_json::to_vec(&vn::Sobre {
                firma: STANDARD.encode(clave.sign(&vn::mensaje(&contenido)).as_ref()),
                contenido: STANDARD.encode(contenido),
            })
            .unwrap()
        };
        let carpeta = std::env::temp_dir().join(format!("binam-reemision-{}", crate::pbip::temp_stamp()));
        let ajustes = NetworkSettings::from_path(Some(carpeta.join("settings.json")));
        let probar = |version: &str| comprobar_manifiesto(&sobre(version), &[publica], "0.1.0", &ajustes);
        assert!(probar("0.1.1").unwrap().is_some());
        assert!(probar("0.1.3").unwrap().is_some());
        assert!(probar("0.1.1").is_err());
        assert!(probar("0.1.0").is_err());
        assert!(probar("0.1.3").unwrap().is_some());
        assert_eq!(ajustes.update_seen().as_deref(), Some("0.1.3"));
        fs::remove_dir_all(carpeta).unwrap();
    }

    #[test]
    fn buscar_a_mano_recupera_el_aviso_cerrado() {
        let carpeta = std::env::temp_dir().join(format!("binam-omitida-{}", crate::pbip::temp_stamp()));
        let ajustes = NetworkSettings::from_path(Some(carpeta.join("settings.json")));
        ajustes.update_permission(true, None).unwrap();
        ajustes.omit_update("0.1.1").unwrap();
        let estado = Actualizador::default();
        estado.trabajo.lock().unwrap().fase = "buscando"; // no abre la red
        estado.route(&ajustes, "POST", "/api/version/buscar", br#"{"manual":false}"#);
        assert_eq!(ajustes.update_omitted().as_deref(), Some("0.1.1"));
        estado.route(&ajustes, "POST", "/api/version/buscar", br#"{"manual":true}"#);
        assert_eq!(ajustes.update_omitted().as_deref(), Some(""));
        fs::remove_dir_all(carpeta).unwrap();
    }

    #[test]
    fn el_permiso_ausente_negado_o_bloqueado_no_inicia_red() {
        assert!(!permitido(None, false));
        assert!(!permitido(Some(false), false));
        assert!(!permitido(Some(true), true));
        assert!(permitido(Some(true), false));
    }
}
