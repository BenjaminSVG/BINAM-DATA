//! Casos de un usuario normal, sin corpus: los valores esperados se calculan a mano a partir de los datos de cada test.
use dax_eval::{Model, Value};

#[test]
fn path_sobre_una_tabla_de_la_consulta_se_comporta_como_tabla_calculada() {
    let mut m = Model::empty();
    let r = m.run_dax(r#"DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, {{1, BLANK()}, {2, 9}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))"#).unwrap();
    assert_eq!(r[0].rows[1][2], Value::Str("9|2".into()));
    assert!(m.run_dax(r#"DEFINE TABLE E = DATATABLE("id", STRING, "pid", STRING, {{"x", BLANK()}, {"y", "x"}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))"#).is_err());
}

/// Una sola celda: `EVALUATE ROW("x", expr)`.
fn valor(m: &mut Model, expr: &str) -> Value {
    m.run_dax(&format!("EVALUATE ROW(\"x\", {expr})")).unwrap_or_else(|e| panic!("{expr}: {}", e.0))[0].rows[0][0].clone()
}

#[test]
fn relacion_entre_texto_y_entero_empareja_como_en_desktop() {
    for (fk, pk) in [(serde_json::json!(["101", "101", "102", "999"]), serde_json::json!([101, 102])), (serde_json::json!([101, 101, 102, 999]), serde_json::json!(["101", "102"]))] {
        let mut m = Model::from_case(&serde_json::json!({
            "tables": {
                "V": { "columns": [{ "name": "k", "values": fk }, { "name": "n", "values": [1, 2, 4, 8] }] },
                "D": { "columns": [{ "name": "k", "values": pk }, { "name": "mes", "values": ["Ene", "Feb"] }] }
            },
            "relationships": [{ "from": ["V", "k"], "to": ["D", "k"], "active": true, "both": true }],
            "measures": {}
        }))
        .unwrap();
        assert_eq!(valor(&mut m, r#"CALCULATE(SUM(V[n]), D[mes] = "Ene")"#), Value::Num(3.0));
        assert_eq!(valor(&mut m, "CALCULATE(SUM(V[n]), TREATAS(VALUES(D[k]), V[k]))"), Value::Num(7.0));
        assert_eq!(valor(&mut m, r#"COUNTROWS(FILTER(V, RELATED(D[mes]) = "Feb"))"#), Value::Num(1.0));
        assert_eq!(valor(&mut m, "CALCULATE(COUNTROWS(D), V[n] = 4)"), Value::Num(1.0));
    }
}

/// Tienda pequeña: V tiene una venta (7) con un producto que no existe en P, y P un producto sin ventas (Lapiz).
fn tienda() -> Model {
    use serde_json::json;
    let dia = |n: i64| dax_eval::iso(1_704_067_200 + n * 86_400);
    let fechas: Vec<String> = (0..731).map(dia).collect();
    let d = |s: &str| json!({ "date": format!("{s}T00:00:00") });
    Model::from_case(&json!({
        "tables": {
            "P": { "columns": [
                { "name": "id", "values": [1, 2, 3, 4] },
                { "name": "nom", "values": ["Cafe", "Te", "Jabon", "Lapiz"] },
                { "name": "cat", "values": ["Alim", "Alim", "Limp", "Pap"] },
                { "name": "precio", "values": [5, 3, 2, 1] } ]},
            "C": { "columns": [{ "name": "id", "values": ["A", "B"] }, { "name": "pais", "values": ["PY", "AR"] }]},
            "V": { "columns": [
                { "name": "id", "values": [1, 2, 3, 4, 5, 6] },
                { "name": "fecha", "values": [d("2024-01-10"), d("2024-01-20"), d("2024-02-05"), d("2025-01-15"), d("2025-02-10"), d("2025-02-20")] },
                { "name": "p", "values": [1, 2, 3, 1, 9, 2] },
                { "name": "c", "values": ["A", "A", "B", "B", "A", "A"] },
                { "name": "q", "values": [2, 1, 5, 4, 1, 3] },
                { "name": "imp", "values": [10, 3, 10, 20, 7, 9] },
                { "name": "txt", "values": ["2", "1", "siete", "4", "1", null] } ]},
            "F": { "columns": [
                { "name": "Fecha", "values": fechas.iter().map(|f| json!({ "date": f })).collect::<Vec<_>>() },
                { "name": "Año", "values": fechas.iter().map(|f| f[..4].parse::<i64>().unwrap()).collect::<Vec<_>>() },
                { "name": "Mes", "values": fechas.iter().map(|f| f[5..7].parse::<i64>().unwrap()).collect::<Vec<_>>() } ]},
            "D": { "columns": [{ "name": "k", "values": ["a", "a", "b"] }, { "name": "n", "values": [1, 1, 2] }]}
        },
        "relationships": [
            { "from": ["V", "p"], "to": ["P", "id"], "active": true, "both": false },
            { "from": ["V", "c"], "to": ["C", "id"], "active": true, "both": false },
            { "from": ["V", "fecha"], "to": ["F", "Fecha"], "active": true, "both": false }
        ],
        "measures": { "T": { "home": "V", "expression": "SUM(V[imp])" }, "SD": { "home": "D", "expression": "SUM(D[n])" } }
    }))
    .unwrap()
}

fn corto(v: &Value) -> String {
    match v {
        Value::Blank => "_".into(),
        Value::Date(d) => dax_eval::iso(*d)[..10].into(),
        other => dax_eval::text(other),
    }
}

/// Comprueba `expr` (valor suelto) o `EVALUATE ...` (última columna de cada fila, separada por espacios).
fn comprueba(casos: &[(&str, &str)]) {
    let mut m = tienda();
    let mut mal = vec![];
    for (e, esperado) in casos {
        let q = if e.starts_with("EVALUATE") || e.starts_with("DEFINE") { e.to_string() } else { format!("EVALUATE ROW(\"x\", {e})") };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run_dax(&q)));
        let got = match r {
            Err(_) => "PANICO".to_string(),
            Ok(Err(e)) => format!("ERROR {}", e.0),
            Ok(Ok(r)) => r[0].rows.iter().map(|f| corto(f.last().unwrap())).collect::<Vec<_>>().join(" "),
        };
        if got != *esperado && !(*esperado == "ERROR" && got.starts_with("ERROR")) {
            mal.push(format!("{e}\n      esperado {esperado}\n      obtenido {got}"));
        }
    }
    assert!(mal.is_empty(), "{} de {} mal:\n{}", mal.len(), casos.len(), mal.join("\n"));
}

#[test]
fn predicados_de_calculate() {
    comprueba(&[
        (r#"CALCULATE([T], P[cat] = "Alim" || P[cat] = "Limp")"#, "52"),
        (r#"CALCULATE([T], P[cat] = "Alim" && P[nom] = "Cafe")"#, "30"),
        (r#"CALCULATE([T], P[cat] = "Alim" || P[nom] = "Jabon")"#, "52"),
        ("CALCULATE([T], YEAR(F[Fecha]) = 2024)", "23"),
        ("CALCULATE([T], F[Fecha] >= DATE(2024, 2, 1) && F[Fecha] <= DATE(2025, 1, 31))", "30"),
        (r#"CALCULATE([T], "Alim" = P[cat])"#, "42"),
        (r#"CALCULATE([T], LEFT(P[nom], 1) = "C")"#, "30"),
        (r#"CALCULATE([T], CONTAINSSTRING(P[nom], "e"))"#, "42"),
        (r#"CALCULATE([T], NOT P[cat] IN { "Alim" })"#, "17"),
        (r#"CALCULATE([T], NOT (P[cat] = "Alim"))"#, "17"),
        (r#"CALCULATE([T], P[cat] <> "Alim")"#, "17"),
        ("CALCULATE([T], ISBLANK(P[cat]))", "7"),
        ("CALCULATE([T], P[cat] = BLANK())", "7"),
        ("CALCULATE([T], F[Año] = MAX(F[Año]))", "36"),
        ("CALCULATE([T], F[Año] = MAX(F[Año]) - 1)", "23"),
        ("CALCULATE([T], V[q] > V[p])", "49"),
        (r#"VAR c = "Alim" RETURN CALCULATE([T], P[cat] = c)"#, "42"),
        (r#"CALCULATE([T], P[cat] = "Alim", FILTER(V, V[q] > 1))"#, "39"),
        (r#"CALCULATE([T], V[c] = "A", FILTER(V, V[q] > 1))"#, "19"),
        (r#"CALCULATE([T], FILTER(V, V[q] > 1), V[c] = "A")"#, "19"),
        (r#"CALCULATE([T], FILTER(V, V[q] > 1), FILTER(V, V[c] = "A"))"#, "19"),
        (r#"CALCULATE([T], P[cat] = "Alim", ALL(P))"#, "42"),
        (r#"CALCULATE(CALCULATE([T], P[cat] = "Alim"), P[cat] = "Limp")"#, "42"),
        (r#"CALCULATE(CALCULATE([T], KEEPFILTERS(P[cat] = "Alim")), P[cat] = "Limp")"#, "_"),
        (r#"CALCULATE(CALCULATE([T], ALL(P[cat])), P[cat] = "Limp")"#, "59"),
        (r#"CALCULATE(CALCULATE([T], V[c] = "A"), FILTER(V, V[c] = "B"))"#, "_"),
        (r#"CALCULATE(SUM(V[imp]), (V[p], V[c]) IN { (1, "A"), (2, "A") })"#, "22"),
        ("CALCULATE([T], ALL(P), ALL(F))", "59"),
    ]);
}

#[test]
fn contexto_de_fila_en_columnas_calculadas() {
    comprueba(&[
        (r#"EVALUATE ADDCOLUMNS(V, "x", CALCULATE(SUM(V[imp]), FILTER(V, V[p] = EARLIER(V[p]))))"#, "30 12 10 30 7 12"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", CALCULATE(SUM(V[imp]), ALLEXCEPT(V, V[c])))"#, "29 29 30 30 29 29"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", CALCULATE([T], ALLEXCEPT(V, V[c])))"#, "29 29 30 30 29 29"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", CALCULATE([T], ALL(V)))"#, "59 59 59 59 59 59"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", [T])"#, "10 3 10 20 7 9"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", SUM(V[imp]))"#, "59 59 59 59 59 59"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", COUNTROWS(FILTER(V, V[fecha] < EARLIER(V[fecha]))) + 1)"#, "1 2 3 4 5 6"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", COUNTROWS(FILTER(C, C[id] = V[c])))"#, "1 1 1 1 1 1"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", MAXX(FILTER(P, P[id] = V[p]), P[nom]))"#, "Cafe Te Jabon Cafe _ Te"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", LOOKUPVALUE(P[nom], P[id], V[p], "falta"))"#, "Cafe Te Jabon Cafe falta Te"),
        (r#"EVALUATE ADDCOLUMNS(V, "x", RELATED(P[nom]))"#, "Cafe Te Jabon Cafe _ Te"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", COUNTROWS(RELATEDTABLE(V)))"#, "2 2 1 _"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", SUMX(RELATEDTABLE(V), V[q] * P[precio]))"#, "30 12 10 _"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", CALCULATE(SUM(V[imp])))"#, "30 12 10 _"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", VAR i = P[id] RETURN CALCULATE(SUM(V[imp]), ALL(V), V[p] = i))"#, "30 12 10 _"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", RANKX(P, [T]))"#, "1 2 3 4"),
        (r#"EVALUATE ADDCOLUMNS(P, "x", RANKX(FILTER(P, P[cat] = EARLIER(P[cat])), P[precio]))"#, "1 2 1 1"),
        (r#"EVALUATE ADDCOLUMNS(D, "x", [SD])"#, "2 2 2"),
        ("SUMX(D, [SD])", "6"),
        ("SUMX(P, SUMX(FILTER(V, V[p] = P[id]), V[q] * P[precio]))", "52"),
        ("SUMX(VALUES(P[id]), SUMX(FILTER(ALL(V), V[p] = P[id]), V[imp]))", "52"),
        (r#"EVALUATE ADDCOLUMNS(VALUES(V[p]), "x", COUNTROWS(FILTER(ALL(V), V[p] = EARLIER(V[p]))))"#, "2 2 1 1"),
        (r#"EVALUATE ADDCOLUMNS(VALUES(V[c]), "x", SUMX(FILTER(ALL(V), V[c] = "A"), V[imp]))"#, "29 29"),
        ("SUMX(FILTER(V, RELATED(P[cat]) = \"Alim\"), V[imp])", "42"),
        ("SUMX(V, V[q] * RELATED(P[precio]))", "52"),
    ]);
}

#[test]
fn filtros_de_visual_y_porcentajes() {
    comprueba(&[
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", [T])"#, "42 10 7"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[nom], "x", CALCULATE([T], ALL(V)))"#, "59 59 59 59 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", CALCULATE([T], REMOVEFILTERS(V)))"#, "59 59 59 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", CALCULATE([T], ALLSELECTED(V)))"#, "59 59 59 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", CALCULATE([T], ALLSELECTED()))"#, "59 59 59 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], TREATAS({"Alim", "Limp"}, P[cat]), "x", CALCULATE([T], ALLSELECTED(P[cat])))"#, "52 52"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], TREATAS({"Alim", "Limp"}, P[cat]), "x", CALCULATE([T], ALLSELECTED(P)))"#, "52 52"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", CALCULATE([T], ALLEXCEPT(V, P[cat])))"#, "42 10 7"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[cat], "x", IF(NOT ISBLANK([T]), SUMX(ALL(P), [T])))"#, "59 59 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[nom], "x", RANKX(ALL(P), [T]))"#, "1 2 3 5 4"),
        (r#"EVALUATE SUMMARIZECOLUMNS(P[nom], "x", RANKX(ALL(P[nom]), [T]))"#, "1 2 3 5 4"),
        (r#"EVALUATE ADDCOLUMNS(D, "x", RANKX(D, D[n], , DESC, DENSE))"#, "2 2 1"),
        (r#"EVALUATE ADDCOLUMNS(D, "x", RANKX(D, D[n], , ASC, DENSE))"#, "1 1 2"),
        (r#"EVALUATE ADDCOLUMNS(D, "x", RANKX(D, D[n], , ASC))"#, "1 1 3"),
        (r#"EVALUATE SUMMARIZECOLUMNS(F[Año], "x", CALCULATE([T], FILTER(ALL(F), F[Fecha] <= MAX(F[Fecha]))))"#, "23 59"),
        (r#"EVALUATE SUMMARIZECOLUMNS(F[Año], "x", CALCULATE([T], FILTER(ALLSELECTED(F[Fecha]), F[Fecha] <= MAX(F[Fecha]))))"#, "23 59"),
        ("AVERAGEX(VALUES(C[id]), [T])", "29.5"),
        ("SUMX(VALUES(P[cat]), [T])", "59"),
        ("COUNTROWS(VALUES(P[cat]))", "4"),
        ("COUNTROWS(DISTINCT(P[cat]))", "3"),
        ("COUNTROWS(FILTER(VALUES(P[cat]), [T] > 8))", "2"),
        (r#"EVALUATE SUMMARIZE(V, P[cat], "x", SUM(V[imp]))"#, "42 10 7"),
        (r#"EVALUATE GROUPBY(V, P[cat], "x", SUMX(CURRENTGROUP(), V[imp]))"#, "42 10 7"),
        (r#"EVALUATE TOPN(1, ADDCOLUMNS(VALUES(P[nom]), "x", [T]), [x], DESC)"#, "30"),
        (r#"SUMX(TOPN(2, VALUES(P[nom]), [T]), [T])"#, "42"),
        ("DISTINCTCOUNT(P[cat])", "3"),
    ]);
}

#[test]
fn inteligencia_de_tiempo() {
    comprueba(&[
        (r#"EVALUATE ADDCOLUMNS(VALUES(F[Año]), "x", TOTALYTD([T], F[Fecha]))"#, "23 36"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(SUMMARIZE(F, F[Año], F[Mes]), F[Mes] < 4), "x", TOTALYTD([T], F[Fecha]))"#, "13 23 23 20 36 36"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(SUMMARIZE(F, F[Año], F[Mes]), F[Mes] < 4), "x", TOTALQTD(SUM(V[imp]), F[Fecha]))"#, "13 23 23 20 36 36"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(SUMMARIZE(F, F[Año], F[Mes]), F[Mes] < 3), "x", CALCULATE([T], SAMEPERIODLASTYEAR(F[Fecha])))"#, "_ _ 13 10"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(SUMMARIZE(F, F[Año], F[Mes]), F[Mes] < 3), "x", CALCULATE([T], DATEADD(F[Fecha], -1, MONTH)))"#, "_ 13 _ 20"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(SUMMARIZE(F, F[Año], F[Mes]), F[Mes] < 3), "x", CALCULATE([T], PREVIOUSMONTH(F[Fecha])))"#, "_ 13 _ 20"),
        (r#"EVALUATE ADDCOLUMNS(VALUES(F[Año]), "x", CALCULATE([T], PARALLELPERIOD(F[Fecha], -1, YEAR)))"#, "_ 23"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(F, DAY(F[Fecha]) = 20 && F[Mes] = 1), "x", TOTALYTD([T], F[Fecha]))"#, "13 20"),
        (r#"EVALUATE ADDCOLUMNS(FILTER(F, DAY(F[Fecha]) = 20 && F[Mes] = 1), "x", TOTALMTD([T], F[Fecha]))"#, "13 20"),
        (r#"CALCULATE([T], DATESINPERIOD(F[Fecha], MAX(F[Fecha]), -1, YEAR))"#, "36"),
        (r#"CALCULATE([T], DATESBETWEEN(F[Fecha], DATE(2024, 2, 1), DATE(2025, 1, 31)))"#, "30"),
        (r#"CALCULATE([T], DATESBETWEEN(F[Fecha], BLANK(), DATE(2024, 1, 31)))"#, "13"),
        // año fiscal hasta el 31 de enero: del 1/2/2025 en adelante son 7 + 9
        (r#"CALCULATE([T], DATESYTD(F[Fecha], "1/31"))"#, "16"),
        (r#"CALCULATE([T], DATESYTD(F[Fecha], "31/1"))"#, "16"),
        (r#"CALCULATE(CALCULATE([T], PREVIOUSYEAR(F[Fecha], "1/31")), F[Año] = 2025, F[Mes] = 6)"#, "30"),
        (r#"CALCULATE([T], LASTDATE(V[fecha]))"#, "9"),
        (r#"CALCULATE([T], FIRSTNONBLANK(F[Fecha], CALCULATE(COUNTROWS(V))))"#, "10"),
        (r#"CALCULATE([T], DATESYTD(F[Fecha]), F[Mes] = 1)"#, "20"),
        ("COUNTROWS(DATESMTD(F[Fecha]))", "31"),
    ]);
}

#[test]
fn tipos_conversiones_y_errores() {
    comprueba(&[
        ("COUNT(V[fecha])", "6"),
        ("COUNT(P[nom])", "4"),
        ("COUNT(V[txt])", "5"),
        ("COUNTX(V, V[fecha])", "6"),
        ("COUNTX(V, V[txt])", "5"),
        (r#"COUNTROWS(FILTER(V, (V[p], V[c]) IN { (1, "A"), (2, "A") }))"#, "3"),
        (r#"COUNTROWS(FILTER(V, V[c] = "A" && V[q]))"#, "4"),
        ("IF(1 && 2, 10, 20)", "10"),
        ("IF(0 || 2, 10, 20)", "10"),
        ("COUNTROWS(FILTER(V, V[q] - 1))", "4"),
        ("INT(SUMX(FILTER(V, V[id] <= 2), DATE(2024, 1, 31) - V[fecha]))", "32"),
        ("(DATE(2024, 1, 31) - DATE(2024, 1, 10)) * 1", "21"),
        ("(DATE(2024, 1, 31) - DATE(2024, 1, 10)) / 7", "3"),
        ("1 + DATE(2024, 1, 31)", "2024-02-01"),
        ("INT(AVERAGEX(FILTER(V, V[id] <= 2), DATE(2024, 1, 31) - V[fecha]))", "16"),
        (r#""8" * 2"#, "16"),
        (r#""8" + 1"#, "9"),
        (r#"-"8""#, "-8"),
        (r#"IFERROR("siete" * 1, -1)"#, "-1"),
        ("SUMX(V, IFERROR(VALUE(V[txt]), 0))", "8"),
        ("SUMX(V, IFERROR(V[txt] * 1, 0))", "8"),
        ("SUMX(V, V[txt] * 1)", "ERROR"),
        ("DIVIDE(1)", "ERROR"),
        ("LEFT()", "ERROR"),
        ("SUMX(V)", "ERROR"),
        ("CALCULATE()", "ERROR"),
        ("TOTALYTD([T])", "ERROR"),
        ("SWITCH()", "ERROR"),
        ("RELATED()", "ERROR"),
        ("RANKX(P)", "ERROR"),
        ("COUNTROWS(FILTER(V))", "ERROR"),
        ("COUNTROWS(DATEADD(F[Fecha]))", "ERROR"),
        ("COUNTROWS(TOPN(1))", "ERROR"),
        ("COUNTROWS(ADDCOLUMNS())", "ERROR"),
        ("CONCATENATEX(V)", "ERROR"),
        (r#"CONCATENATEX(P, P[nom], ", ", P[nom], ASC)"#, "Cafe, Jabon, Lapiz, Te"),
        (r#"SWITCH(TRUE(), [T] > 100, "alto", [T] > 50, "medio", "bajo")"#, "medio"),
        ("COUNTROWS(GENERATESERIES(DATE(2024, 1, 1), DATE(2024, 1, 31)))", "31"),
        ("COUNTROWS(CALENDAR(MIN(V[fecha]), MAX(V[fecha])))", "408"),
        ("MEDIANX(V, V[imp])", "9.5"),
        ("DATEDIFF(DATE(2024, 1, 10), DATE(2024, 3, 1), MONTH)", "2"),
    ]);
}

/// Los índices se conservan entre consultas: una tabla de la consulta que tapa a otra del modelo no debe dejarlos viejos.
#[test]
fn define_table_no_deja_indices_viejos() {
    let mut m = tienda();
    let q = r#"EVALUATE ROW("x", CALCULATE([T], P[cat] = "Alim"))"#;
    let cel = |m: &mut Model, q: &str| m.run_dax(q).unwrap()[0].rows[0][0].clone();
    assert_eq!(cel(&mut m, q), Value::Num(42.0));
    cel(&mut m, r#"DEFINE TABLE P = DATATABLE("id", INTEGER, "cat", STRING, {{1, "Otro"}, {3, "Alim"}}) EVALUATE ROW("x", CALCULATE([T], P[cat] = "Alim"))"#);
    assert_eq!(cel(&mut m, q), Value::Num(42.0));
    assert_eq!(cel(&mut m, r#"DEFINE MEASURE V[T] = SUM(V[q]) EVALUATE ROW("x", CALCULATE([T], P[cat] = "Alim"))"#), Value::Num(10.0));
    assert_eq!(cel(&mut m, q), Value::Num(42.0));
}

#[test]
fn los_indices_entre_consultas_no_quedan_obsoletos_con_define_table() {
    // los indices se conservan entre consultas; DEFINE TABLE sustituye datos y obliga a rehacerlos (R58)
    let mut m = tienda();
    let q = r#"EVALUATE ROW("x", CALCULATE([T], P[cat] = "Alim"))"#;
    let antes = m.run_dax(q).unwrap()[0].rows[0][0].clone();
    m.run_dax(r#"DEFINE TABLE P = DATATABLE("id", INTEGER, "nom", STRING, "cat", STRING, "precio", INTEGER, {{3, "x", "Alim", 1}}) EVALUATE ROW("x", CALCULATE([T], P[cat] = "Alim"))"#).unwrap();
    assert_eq!(m.run_dax(q).unwrap()[0].rows[0][0], antes);
    assert_eq!(antes, Value::Num(42.0));
}

#[test]
fn r119_empate_en_el_orden_del_visual_se_resuelve_por_nombre() {
    let mut m = Model::empty();
    let names = ["Oso", "Nube", "Friday", "año"];
    m.set_table("T", vec![("N".into(), names.iter().map(|n| Value::Str((*n).into())).collect())]);
    let q = dax_eval::Query { groups: vec![("T".into(), "N".into())], measures: vec![("Uno".into(), "1".into(), "T".into())], filters: vec![], order: Some((1, true)), limit: 0 };
    let got: Vec<Value> = m.query(&q).unwrap().rows.into_iter().map(|r| r[0].clone()).collect();
    assert_eq!(got, ["año", "Friday", "Nube", "Oso"].map(|n| Value::Str(n.into())));
}

#[test]
fn r111_relacion_bidireccional_varios_a_uno_se_informa_y_filtra_en_las_dos_direcciones() {
    let mut m = Model::empty();
    let col = |v: &[f64]| v.iter().map(|&n| Value::Num(n)).collect::<Vec<_>>();
    m.set_table("Ventas", vec![("Fecha".into(), col(&[1.0, 1.0, 2.0]))]);
    m.set_table("Fechas", vec![("Fecha".into(), col(&[1.0, 2.0, 3.0]))]);
    m.add_relationship(("Ventas".into(), "Fecha".into()), ("Fechas".into(), "Fecha".into())).unwrap();
    m.rels[0].both = true;
    let r = m.run_dax(r#"EVALUATE SELECTCOLUMNS(INFO.VIEW.RELATIONSHIPS(), "c", [CrossFilteringBehavior], "r", [Relationship])"#).unwrap();
    assert_eq!(r[0].rows, vec![vec![Value::Str("BothDirections".into()), Value::Str("'Ventas'[Fecha] *[<->]1 'Fechas'[Fecha]".into())]]);
    assert_eq!(valor(&mut m, "CALCULATE(COUNTROWS(Fechas), Ventas)"), Value::Num(2.0));
}
