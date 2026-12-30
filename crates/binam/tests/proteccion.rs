//! Proyecto protegido con contraseña, por las mismas rutas que usa la interfaz.

use binam::App;
use serde_json::{json, Value};

const CLAVE: &str = "contraseña de la prueba";

fn app() -> App {
    let mut app = App::new();
    app.local = true;
    let proyecto = json!({
        "name": "SECRETONOMBRE",
        "tables": { "SECRETOTABLA": { "columns": [{ "name": "SECRETOCOLUMNA", "dtype": "string" }], "rows": [["SECRETOCELDA"]] } },
        "relationships": [], "measures": {},
    });
    let (estado, r) = pide(&mut app, "POST", "/api/project", &proyecto);
    assert_eq!(estado, 200, "{r}");
    app
}

fn pide(app: &mut App, metodo: &str, ruta: &str, cuerpo: &Value) -> (u16, Value) {
    let cuerpo = if cuerpo.is_null() { Vec::new() } else { cuerpo.to_string().into_bytes() };
    let r = app.handle(metodo, ruta, &cuerpo);
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn proteger(app: &mut App) -> Value {
    assert_eq!(pide(app, "POST", "/api/proteccion", &json!({ "contrasena": CLAVE })).0, 200);
    pide(app, "GET", "/api/project", &Value::Null).1
}

#[test]
fn el_proyecto_sale_cifrado_y_solo_entra_con_la_contrasena() {
    let mut origen = app();
    assert!(pide(&mut origen, "GET", "/api/model", &Value::Null).1["protegido"].is_null());
    assert_eq!(pide(&mut origen, "POST", "/api/proteccion", &json!({ "contrasena": "corta" })).0, 400);
    let sobre = proteger(&mut origen);
    assert_eq!(sobre["binam"], "cifrado-proyecto");
    assert!(!sobre.to_string().contains("SECRETO") && !sobre.to_string().contains(CLAVE));
    let modelo = pide(&mut origen, "GET", "/api/model", &Value::Null).1;
    assert!(modelo["protegido"] == true && !modelo.to_string().contains(CLAVE));

    let mut lector = app();
    lector.name = "abierto".into();
    assert_eq!(pide(&mut lector, "POST", "/api/project", &sobre).1["status"], "pending_password");
    let mut mala = sobre.clone();
    mala["contrasena"] = json!("otra contraseña larga");
    assert_eq!(pide(&mut lector, "POST", "/api/project", &mala).0, 403);
    assert_eq!(lector.name, "abierto", "un fallo no pierde el informe abierto");

    let mut buena = sobre.clone();
    buena["contrasena"] = json!(CLAVE);
    let (estado, r) = pide(&mut lector, "POST", "/api/project", &buena);
    assert_eq!(estado, 200, "{r}");
    assert!(r["protegido"] == true && lector.name == "SECRETONOMBRE");
    assert_eq!(pide(&mut lector, "GET", "/api/project", &Value::Null).1["binam"], "cifrado-proyecto");

    // abrir otro informe olvida la contraseña
    lector.load_sample();
    assert!(pide(&mut lector, "GET", "/api/project", &Value::Null).1["tables"].is_object());
}

#[test]
fn quitar_la_proteccion_y_no_abrir_sin_contrasena() {
    let mut a = app();
    let sobre = proteger(&mut a);
    let error = App::new().open_project(&sobre).unwrap_err();
    assert!(error.contains("protegido con contraseña"), "{error}");
    assert_eq!(pide(&mut a, "POST", "/api/proteccion", &json!({ "quitar": true })).1["protegido"], false);
    assert!(pide(&mut a, "GET", "/api/project", &Value::Null).1["tables"].is_object());
    let mut remoto = app();
    remoto.local = false;
    assert_eq!(pide(&mut remoto, "POST", "/api/proteccion", &json!({ "contrasena": CLAVE })).0, 403);
}

/// Un byte cambiado en cualquier parte del archivo, cortarlo o alargarlo: error y el informe abierto intacto.
#[test]
fn un_archivo_alterado_no_se_abre_ni_sustituye_al_abierto() {
    let texto = proteger(&mut app()).to_string();
    let mut lector = app();
    lector.name = "abierto".into();
    let antes = pide(&mut lector, "GET", "/api/project", &Value::Null).1;
    let mut intenta = |archivo: &[u8], que: &str| {
        // la interfaz añade la contraseña al sobre; si el texto ya no es JSON, el servidor lo rechaza tal cual
        let cuerpo = match serde_json::from_slice::<Value>(archivo) {
            Ok(mut j) if j.is_object() => {
                j["contrasena"] = json!(CLAVE);
                j.to_string().into_bytes()
            }
            _ => archivo.to_vec(),
        };
        let r = lector.handle("POST", "/api/project", &cuerpo);
        let respuesta = String::from_utf8_lossy(&r.body);
        assert!(r.status >= 400, "{que}: {} {respuesta:.200}", r.status);
        assert!(respuesta.contains("error") && !respuesta.contains("SECRETO"), "{que}: {respuesta:.200}");
        assert_eq!(pide(&mut lector, "GET", "/api/project", &Value::Null).1, antes, "{que}");
    };
    // cada byte de la cabecera y de la sal; del texto cifrado, el nonce, el medio y la etiqueta
    let datos = texto.find("\"datos\":\"").unwrap() + 9;
    let fin = datos + texto[datos..].find('"').unwrap();
    let fuera_de_datos = (0..datos).chain(fin..texto.len());
    for i in fuera_de_datos.chain([datos, datos + 8, datos + 15, (datos + fin) / 2, fin - 12, fin - 4]) {
        let mut b = texto.clone().into_bytes();
        b[i] ^= 1;
        intenta(&b, &format!("byte {i}: {}", &texto[i..(i + 12).min(texto.len())]));
    }
    for corte in [0, 1, datos, fin, texto.len() - 1] {
        intenta(&texto.as_bytes()[..corte], &format!("cortado a {corte}"));
    }
    for resto in ["x", "{}", "\0", &texto] {
        intenta(format!("{texto}{resto}").as_bytes(), "datos añadidos");
    }
}

/// Cabecera, sal y contenido de un archivo no sirven en otro, aunque la contraseña sea la misma.
#[test]
fn piezas_intercambiadas_y_sal_y_nonce_nuevos() {
    let mut a = app();
    let (uno, dos) = (proteger(&mut a), proteger(&mut a));
    assert_ne!(uno["salt"], dos["salt"], "sal nueva cada vez que se pone la contraseña");
    assert_ne!(uno["datos"], dos["datos"]);
    // guardar otra vez sin tocar la contraseña: misma sal (solo queda la clave derivada), nonce nuevo
    let tres = pide(&mut a, "GET", "/api/project", &Value::Null).1;
    assert_eq!(dos["salt"], tres["salt"]);
    assert_ne!(&dos["datos"].as_str().unwrap()[..16], &tres["datos"].as_str().unwrap()[..16], "nonce nuevo");
    for campo in ["salt", "datos"] {
        let mut mezcla = uno.clone();
        mezcla[campo] = dos[campo].clone();
        mezcla["contrasena"] = json!(CLAVE);
        assert_eq!(pide(&mut app(), "POST", "/api/project", &mezcla).0, 403, "{campo}");
    }
}

/// Si guardar encima falla, el archivo anterior queda como estaba y no quedan temporales.
#[cfg(windows)]
#[test]
fn un_guardado_fallido_no_dana_el_archivo_anterior() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("binam-guardado-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ruta = dir.join("informe.binam");
    let anterior = proteger(&mut app()).to_string();
    binam::guardar_atomico(&ruta, anterior.as_bytes()).unwrap();
    // otro programa lo tiene abierto sin compartirlo: el reemplazo falla
    let ocupado = std::fs::OpenOptions::new().read(true).share_mode(0).open(&ruta).unwrap();
    assert!(binam::guardar_atomico(&ruta, b"nuevo contenido").is_err());
    drop(ocupado);
    assert_eq!(std::fs::read_to_string(&ruta).unwrap(), anterior);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "sin temporales");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Las exportaciones de un informe protegido pasan el proyecto al convertidor sin archivos temporales.
#[test]
fn exportar_un_informe_protegido_funciona_sin_temporales() {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        eprintln!("sin convertidor: se omite");
        return;
    }
    let mut a = app();
    proteger(&mut a);
    let dir = std::env::temp_dir().join(format!("binam-proteccion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bim = a.export_model("bim", "").unwrap();
    assert!(bim["files"][0]["text"].as_str().unwrap().contains("SECRETOTABLA"));
    for nombre in ["salida.pbit", "salida.pbix"] {
        let ruta = dir.join(nombre);
        let cuerpo = json!({ "path": ruta.to_string_lossy() });
        let (estado, r) = pide(&mut a, "POST", &format!("/api/export_{}", &nombre[7..]), &cuerpo);
        assert_eq!(estado, 200, "{r}");
        assert!(ruta.is_file());
    }
    std::fs::remove_dir_all(dir).unwrap();
}
