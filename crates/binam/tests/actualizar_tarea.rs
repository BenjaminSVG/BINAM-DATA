//! Tarea real de Windows en `\Binam Data\pruebas\`, que se borra al terminar. Necesita `BINAM_TAREA_EXE` (un BinamData.exe de
//! release, sin consola): `cargo test -p binam --test actualizar_tarea -- --ignored`
#![cfg(windows)]
use binam::{tarea, tareas};
use serde_json::json;
use std::path::PathBuf;

#[test]
#[ignore = "crea una tarea de Windows de prueba"]
fn una_tarea_real_actualiza_una_ruta_con_espacios_tildes_y_ampersand() {
    let exe = PathBuf::from(std::env::var("BINAM_TAREA_EXE").expect("BINAM_TAREA_EXE"));
    let carpeta = r"\Binam Data\pruebas\";
    let datos = std::env::temp_dir().join(format!("binam prueba & año {}", std::process::id()));
    std::fs::create_dir_all(&datos).unwrap();
    let ruta = datos.join("Informe de año & más.binam");
    let doc = json!({"openbi": 1, "tables": {"V": {"columns": [{"name": "a", "values": [1]}]}}, "relationships": [], "measures": {},
        "queries": [{"name": "V", "m": "#table({\"a\"}, {{1}, {2}, {3}})"}]});
    std::fs::write(&ruta, doc.to_string()).unwrap();
    let id = tarea::autorizar(&datos, &ruta, &json!({"aprobados": []})).unwrap();
    struct Borrar<'a>(&'a str, String);
    impl Drop for Borrar<'_> {
        fn drop(&mut self) {
            tareas::quitar(self.0, &self.1).unwrap();
        }
    }
    let argumentos = format!("--actualizar-tarea {id} --datos \"{}\"", datos.display());
    let xml = tareas::xml(&json!({"tipo": "diario", "hora": "03:00"}), &exe, &argumentos).unwrap();
    tareas::crear(carpeta, &id, &xml, &datos).unwrap();
    let borrar = Borrar(carpeta, id.clone());
    assert!(tareas::proxima(carpeta, &id).is_some());
    tareas::pausar(carpeta, &id, true).unwrap();
    tareas::pausar(carpeta, &id, false).unwrap();
    tareas::lanzar(carpeta, &id).unwrap();
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while tarea::ultimo_registro(&datos, &id).is_none() && std::time::Instant::now() < limite {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let r = tarea::ultimo_registro(&datos, &id).expect("la tarea dejó registro");
    assert_eq!(r["codigo"], 0, "{r}");
    assert_eq!(r["filas"]["V"], 3);
    drop(borrar);
    assert!(tareas::proxima(carpeta, &id).is_none());
    std::fs::remove_dir_all(datos).unwrap();
}
