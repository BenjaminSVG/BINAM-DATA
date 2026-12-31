//! Consultas de un usuario normal sobre un Excel de ventas (datos propios, `tests/tienda/modelo.json`), con las respuestas
//! medidas en Power BI Desktop (`tests/tienda/desktop.jsonl`): mismo resultado fila a fila, y error donde Desktop da error.
use dax_eval::{Model, Value};
use serde_json::Value as J;


fn igual(a: &Value, b: &J, tipo: &str) -> bool {
    match (a, b) {
        (Value::Blank, J::Null) => true,
        (Value::Date(d), J::String(s)) => dax_eval::iso(*d)[..19] == s[..19],
        (Value::Num(x) | Value::Currency(x), J::String(s)) if tipo == "Double" => dax_eval::text(&Value::Num(*x)) == *s,
        (Value::Bool(x), J::Bool(y)) => x == y,
        (Value::Str(x), J::String(y)) => x.as_ref() == y.as_str(),
        (v, J::Number(n)) if tipo != "String" => {
            let (Value::Num(x) | Value::Currency(x), Some(y)) = (v, n.as_f64()) else { return false };
            (x - y).abs() <= 1e-9 * y.abs().max(1.0)
        }
        _ => false,
    }
}

/// `tope`: consultas que aún no dan lo mismo que Desktop. SOLO puede bajar.
fn compara(mut m: Model, casos: &str, tope: usize) {
    let casos: Vec<J> = casos.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let mut mal = vec![];
    for c in &casos {
        let q = c["q"].as_str().unwrap();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run_dax(q)));
        let fallo = match (r, c["rows"].as_array()) {
            (Err(_), _) => Some("PANICO".to_string()),
            (Ok(Err(_)), None) => None,
            (Ok(Err(e)), Some(_)) => Some(format!("da error: {}", e.0)),
            (Ok(Ok(r)), None) => Some(format!("Desktop da error ({}); aqui {:?}", c["err"].as_str().unwrap_or(""), r[0].rows.first())),
            (Ok(Ok(r)), Some(filas)) => {
                let tipos: Vec<&str> = c["types"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
                let casa = |f: &[Value], g: &J| f.len() == tipos.len() && f.iter().zip(g.as_array().unwrap()).zip(&tipos).all(|((a, b), t)| igual(a, b, t));
                // sin ORDER BY el orden no está garantizado: se comparan como conjuntos
                let mut quedan: Vec<&J> = filas.iter().collect();
                let sobran: Vec<_> = r[0].rows.iter().filter(|f| quedan.iter().position(|g| casa(f, g)).map(|i| quedan.swap_remove(i)).is_none()).collect();
                (!sobran.is_empty() || !quedan.is_empty()).then(|| {
                    let faltan: Vec<String> = quedan.iter().take(3).map(|g| g.to_string()).collect();
                    format!("{} filas de mas {:?}\n      {} de menos {}", sobran.len(), sobran.iter().take(3).collect::<Vec<_>>(), quedan.len(), faltan.join(" "))
                })
            }
        };
        if let Some(f) = fallo {
            mal.push(format!("{q}\n      {f}"));
        }
    }
    println!("{} de {} distintas de Desktop:\n{}", mal.len(), casos.len(), mal.join("\n"));
    assert!(mal.len() <= tope, "{} consultas distintas de Desktop (tope {tope})", mal.len());
}

#[test]
fn tienda_como_en_desktop() {
    let m = serde_json::from_str(include_str!("tienda/modelo.json")).unwrap();
    compara(Model::from_case(&m).unwrap(), include_str!("tienda/desktop.jsonl"), 0);
}

/// Sin datos del modelo (cultura en-US): conversiones, comparaciones, blancos y calendario sobre tablas de la consulta.
#[test]
fn expresiones_sueltas_como_en_desktop() {
    compara(Model::empty(), include_str!("tienda/general.jsonl"), 1);
}
