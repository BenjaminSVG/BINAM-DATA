//! Regresiones de notes/50 (muestra F): referencia a medida calificada por tabla (`BD[VENTA]`)
//! y columnas acentuadas en filtros de CALCULATE («AÑO»: las claves de filtro se guardan en
//! minusculas Unicode y `Table::col` debe encontrarlas).

use dax_eval::{Ctx, Model};
use serde_json::json;

fn model() -> Model {
    Model::from_case(&json!({
        "tables": {
            "BD": { "columns": [
                { "name": "MARCA", "values": ["NIKE", "ADIDAS", "NIKE", "UNDER ARMOUR"] },
                { "name": "AÑO", "values": [2018, 2019, 2018, 2019] },
                { "name": "PRECIO", "values": [10, 20, 30, 40] },
                { "name": "CANTIDAD", "values": [1, 2, 3, 4] }
            ]}
        },
        "relationships": [],
        "measures": {
            "VENTA": { "home": "BD", "expression": "SUMX(BD, BD[PRECIO] * BD[CANTIDAD])" },
            "VTAS2018": { "home": "BD", "expression": "CALCULATE([VENTA], BD[AÑO] = 2018)" },
            "VTAS2019": { "home": "BD", "expression": "CALCULATE([VENTA], BD[AÑO] = 2019)" },
            "VENTASNIKE": { "home": "BD", "expression": "CALCULATE(BD[VENTA], BD[MARCA] = \"NIKE\")" },
            "VARIACION": { "home": "BD", "expression": "BD[VTAS2019] / [VTAS2018] - 1" }
        }
    }))
    .unwrap()
}

fn num(m: &Model, name: &str) -> f64 {
    match m.measure(name, &Ctx::default()).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
        dax_eval::Value::Num(n) | dax_eval::Value::Currency(n) => n,
        dax_eval::Value::Blank => f64::NAN,
        v => panic!("{name}: {v:?}"),
    }
}

#[test]
fn columna_acentuada_en_filtro_de_calculate() {
    // VENTA = 10*1 + 20*2 + 30*3 + 40*4 = 300; AÑO=2018 -> 10 + 90 = 100
    let m = model();
    assert_eq!(num(&m, "VENTA"), 300.0);
    assert_eq!(num(&m, "VTAS2018"), 100.0);
    assert_eq!(num(&m, "VTAS2019"), 200.0);
}

#[test]
fn medida_calificada_por_su_tabla() {
    // VENTASNIKE = CALCULATE(BD[VENTA], MARCA="NIKE") = 10 + 90 = 100
    let m = model();
    assert_eq!(num(&m, "VENTASNIKE"), 100.0);
    // VARIACION = BD[VTAS2019]/[VTAS2018]-1 = 200/100-1 = 1
    assert_eq!(num(&m, "VARIACION"), 1.0);
}

#[test]
fn medida_calificada_sin_coincidir_con_su_casa_es_error() {
    // `OTRA[VENTA]` no es ni columna de OTRA ni su medida: sigue siendo error de contexto de fila.
    let m = Model::from_case(&json!({
        "tables": {
            "BD": { "columns": [{ "name": "x", "values": [1] }] },
            "OTRA": { "columns": [{ "name": "y", "values": [1] }] }
        },
        "relationships": [],
        "measures": { "VENTA": { "home": "BD", "expression": "1" } }
    }))
    .unwrap();
    let e = dax_parser::parse("OTRA[VENTA]").unwrap();
    assert!(m.eval_scalar(&e, &Ctx::default()).is_err());
}
