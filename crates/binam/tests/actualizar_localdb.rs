//! Actualización programada contra SQL Server LocalDB real (crea y borra su propia base):
//! `cargo test -p binam --test actualizar_localdb -- --ignored`
use binam::tarea::{autorizar, ejecutar, id_de, Entorno};
use serde_json::{json, Value};
use std::process::Command;

fn sql(consulta: &str) {
    let ok = Command::new("sqlcmd").args(["-S", r"(localdb)\MSSQLLocalDB", "-E", "-b", "-Q", consulta]).output().unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stdout));
}

#[test]
#[ignore = "requires SQL Server LocalDB and sqlcmd"]
fn cambia_una_fila_y_el_archivo_trae_la_cifra_nueva() {
    let base = format!("binam_actualizar_{}", std::process::id());
    struct Borrar(String);
    impl Drop for Borrar {
        fn drop(&mut self) {
            sql(&format!("ALTER DATABASE {0} SET SINGLE_USER WITH ROLLBACK IMMEDIATE; DROP DATABASE {0}", self.0));
        }
    }
    sql(&format!("CREATE DATABASE {base}"));
    let _borrar = Borrar(base.clone());
    sql(&format!("CREATE TABLE {base}.dbo.V(n int); INSERT {base}.dbo.V VALUES (41)"));
    let datos = std::env::temp_dir().join(&base);
    std::fs::create_dir_all(&datos).unwrap();
    let ruta = datos.join("informe.binam");
    let m = format!(r#"Sql.Database("(localdb)\MSSQLLocalDB", "{base}", [Query="select n from dbo.V"])"#);
    let doc = json!({"openbi": 1, "tables": {"V": {"columns": [{"name": "n", "values": [0]}]}}, "relationships": [], "measures": {},
        "queries": [{"name": "V", "m": m}]});
    std::fs::write(&ruta, doc.to_string()).unwrap();
    let origen = r"tds://(localdb)\mssqllocaldb";
    autorizar(&datos, &ruta, &json!({"aprobados": [origen], "internos": [origen]})).unwrap();
    let e = Entorno { datos: &datos, red: true, reintentos: &[] };
    let leer = || -> Value { serde_json::from_slice(&std::fs::read(&ruta).unwrap()).unwrap() };
    for cifra in [41, 42] {
        sql(&format!("UPDATE {base}.dbo.V SET n = {cifra}"));
        let (codigo, mensaje) = ejecutar(&e, &id_de(&ruta), false);
        assert_eq!(codigo, 0, "{mensaje}");
        assert_eq!(leer()["tables"]["V"]["columns"][0]["values"][0].as_f64(), Some(f64::from(cifra)), "{}", leer());
    }
    std::fs::remove_dir_all(datos).unwrap();
}

fn powershell(orden: &str) {
    let ok = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", orden]).output().unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
}

/// Autoriza, olvida lo que hubiera en memoria (como tras reiniciar Binam Data), ejecuta y devuelve la primera cifra.
fn ejecutar_odbc(datos: &std::path::Path, ruta: &std::path::Path, m: &str) -> f64 {
    let doc = json!({"openbi": 1, "tables": {"V": {"columns": [{"name": "n", "values": [0]}]}}, "relationships": [], "measures": {},
        "queries": [{"name": "V", "m": m}]});
    std::fs::write(ruta, doc.to_string()).unwrap();
    let fuente = binam::tarea::fuentes(&doc).unwrap().remove(0);
    assert_eq!(fuente.tipo, "odbc");
    autorizar(datos, ruta, &json!({"aprobados": [fuente.valor]})).unwrap();
    pq_m::odbc_forget(None);
    let (codigo, mensaje) = ejecutar(&Entorno { datos, red: true, reintentos: &[] }, &id_de(ruta), false);
    assert_eq!(codigo, 0, "{mensaje}");
    let j: Value = serde_json::from_slice(&std::fs::read(ruta).unwrap()).unwrap();
    j["tables"]["V"]["columns"][0]["values"][0].as_f64().unwrap()
}

#[test]
#[ignore = "requires SQL Server LocalDB, sqlcmd and ODBC Driver 18"]
fn odbc_18_a_localdb_con_la_sesion_de_windows() {
    let base = format!("binam_odbc_{}", std::process::id());
    struct Borrar(String);
    impl Drop for Borrar {
        fn drop(&mut self) {
            sql(&format!("ALTER DATABASE {0} SET SINGLE_USER WITH ROLLBACK IMMEDIATE; DROP DATABASE {0}", self.0));
        }
    }
    sql(&format!("CREATE DATABASE {base}"));
    let _borrar = Borrar(base.clone());
    sql(&format!("CREATE TABLE {base}.dbo.V(n int); INSERT {base}.dbo.V VALUES (7)"));
    let datos = std::env::temp_dir().join(&base);
    std::fs::create_dir_all(&datos).unwrap();
    let m = format!(r#"Odbc.Query("Driver={{ODBC Driver 18 for SQL Server}};Server=(localdb)\MSSQLLocalDB;Database={base};Encrypt=optional", "select n from dbo.V")"#);
    assert_eq!(ejecutar_odbc(&datos, &datos.join("informe.binam"), &m), 7.0);
    std::fs::remove_dir_all(datos).unwrap();
}

#[test]
#[ignore = "requires the 64-bit Access driver and ACE OLE DB"]
fn access_con_contrasena_guardada_funciona_tras_reiniciar() {
    let datos = std::env::temp_dir().join(format!("binam_access_{}", std::process::id()));
    std::fs::create_dir_all(&datos).unwrap();
    let db = datos.join("datos de prueba.accdb");
    powershell(&format!(
        "$c=New-Object -ComObject ADOX.Catalog; $c.Create('Provider=Microsoft.ACE.OLEDB.12.0;Data Source={};Jet OLEDB:Database Password=prueba') | Out-Null; $n=$c.ActiveConnection; $n.Execute('CREATE TABLE V (n INT)') | Out-Null; $n.Execute('INSERT INTO V VALUES (9)') | Out-Null; $n.Close()",
        db.display()
    ));
    let cs = format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={}", db.display());
    // la credencial de prueba se borra del Administrador de credenciales pase lo que pase
    struct Olvidar(String);
    impl Drop for Olvidar {
        fn drop(&mut self) {
            let path: String = self.0.bytes().map(|b| format!("%{b:02X}")).collect();
            binam::App::new().handle("DELETE", &format!("/api/odbc/credentials?path={path}"), b"");
        }
    }
    let _olvidar = Olvidar(pq_m::odbc_path(&cs).unwrap());
    let mut app = binam::App::new();
    app.local = true;
    let cuerpo = json!({"cs": cs, "pwd": "prueba", "recordar": true}).to_string();
    let r = app.handle("POST", "/api/odbc/credentials", cuerpo.as_bytes());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let m = format!(r#"Odbc.Query("{cs}", "select n from V")"#);
    assert_eq!(ejecutar_odbc(&datos, &datos.join("informe.binam"), &m), 9.0);
    std::fs::remove_dir_all(datos).unwrap();
}
