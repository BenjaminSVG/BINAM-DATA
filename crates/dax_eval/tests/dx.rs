//! DX: DAX pendientes medidos en Power BI Desktop 2.160 (notes/44-medicion-dax-m.md, seccion A). Los textos y los datos son literales de la medicion.
use dax_eval::{Model, Value};
use serde_json::{json, Value as Json};

fn model_with(extra: Json) -> Model {
    let cats: Vec<Json> = ["Bicicletas", "Accesorios", "Ropa"].iter().flat_map(|c| std::iter::repeat(json!(c)).take(12)).collect();
    let mut case = json!({
        "tables": { "Productos": { "columns": [ { "name": "Categoria", "values": cats } ] } },
        "relationships": [], "measures": {}
    });
    if !extra.is_null() {
        case["info_meta"] = extra;
    }
    Model::from_case(&case).unwrap()
}

fn s(x: &str) -> Value {
    Value::Str(x.into())
}
fn n(x: f64) -> Value {
    Value::Num(x)
}
fn b(x: bool) -> Value {
    Value::Bool(x)
}

const ROLL: &str = r#"ADDMISSINGITEMS(Productos[Categoria],
  SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Productos[Categoria], "isT"), "s", __S__),
  ROLLUPISSUBTOTAL(Productos[Categoria], [isT]))"#;

fn err(m: &mut Model, q: &str) -> String {
    m.run_dax(q).err().unwrap_or_else(|| panic!("debia fallar: {q}")).0
}

#[test]
fn rollupissubtotal_adds_missing_items_with_false_flag() {
    let mut m = model_with(Json::Null);
    let q = ROLL.replace("__S__", r#"IF(SELECTEDVALUE(Productos[Categoria]) = "Bicicletas", 1, IF(ISINSCOPE(Productos[Categoria]), BLANK(), 1))"#);
    let r = m.run_dax(&format!("EVALUATE {q}")).unwrap();
    assert_eq!(r[0].columns, vec!["Productos[Categoria]", "[isT]", "[s]"]);
    assert_eq!(
        r[0].rows,
        vec![vec![s("Bicicletas"), b(false), n(1.0)], vec![Value::Blank, b(true), n(1.0)], vec![s("Accesorios"), b(false), Value::Blank], vec![s("Ropa"), b(false), Value::Blank]]
    );
}

#[test]
fn rollupissubtotal_nothing_to_add_keeps_summarizecolumns_order() {
    let mut m = model_with(Json::Null);
    let r = m.run_dax(&format!("EVALUATE {}", ROLL.replace("__S__", "COUNTROWS(Productos)"))).unwrap();
    assert_eq!(
        r[0].rows,
        vec![vec![s("Bicicletas"), b(false), n(12.0)], vec![s("Accesorios"), b(false), n(12.0)], vec![s("Ropa"), b(false), n(12.0)], vec![Value::Blank, b(true), n(36.0)]]
    );
}

#[test]
fn rollupissubtotal_variant_without_selectedvalue() {
    let mut m = model_with(Json::Null);
    let r = m.run_dax(&format!("EVALUATE {}", ROLL.replace("__S__", "IF(ISINSCOPE(Productos[Categoria]), BLANK(), 1)"))).unwrap();
    assert_eq!(r[0].rows[0], vec![Value::Blank, b(true), n(1.0)]);
    assert_eq!(r[0].rows[1], vec![s("Bicicletas"), b(false), Value::Blank]);
    assert_eq!(r[0].rows.len(), 4);
}

#[test]
fn rollupissubtotal_errors() {
    let mut m = model_with(Json::Null);
    let arg2 = "#Function ROLLUPISSUBTOTAL expects a column reference as argument number 2.";
    let q = r#"EVALUATE ADDMISSINGITEMS(Productos[Categoria], SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Productos[Categoria], "isT"), "s", 1), ROLLUPISSUBTOTAL(Productos[Categoria], "isT"))"#;
    assert_eq!(err(&mut m, q), arg2);
    assert_eq!(err(&mut m, r#"EVALUATE ROW("r", ROLLUPISSUBTOTAL(Productos[Categoria], "isT"))"#), arg2);
    let q = r#"EVALUATE ADDMISSINGITEMS([isT], SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Productos[Categoria], "isT"), "s", 1), ROLLUPISSUBTOTAL(Productos[Categoria], [isT]))"#;
    assert_eq!(err(&mut m, q), "#The ADDMISSINGITEMS function only accepts fully qualified column reference as group by columns.");
}

#[test]
fn naturaljoinusage_is_always_rejected_in_a_query() {
    let mut m = model_with(Json::Null);
    let lit = "#'NATURALJOINUSAGE' function can only be used as a value filter of SUMMARIZECOLUMNS.";
    for q in [
        r#"EVALUATE SUMMARIZECOLUMNS(Productos[Categoria], NATURALJOINUSAGE(TREATAS({"Bicicletas"}, Productos[Categoria])), "n", COUNTROWS(Productos))"#,
        "EVALUATE NATURALJOINUSAGE(Productos)",
        r#"EVALUATE ROW("v", NATURALJOINUSAGE(1))"#,
        r#"EVALUATE SUMMARIZECOLUMNS(Productos[Categoria], KEEPFILTERS(NATURALJOINUSAGE(VALUES(Productos[Categoria]))), "n", COUNTROWS(Productos))"#,
        r#"EVALUATE SUMMARIZECOLUMNS(Productos[Categoria], NATURALJOINUSAGE(1), "n", COUNTROWS(Productos))"#,
    ] {
        assert_eq!(err(&mut m, q), lit, "{q}");
    }
    assert_eq!(err(&mut m, "EVALUATE NATURALJOINUSAGE()"), "#Too few arguments were passed to the NATURALJOINUSAGE function. The minimum argument count for the function is 1.");
    assert_eq!(err(&mut m, "EVALUATE NATURALJOINUSAGE(Productos, Productos)"), "#Too many arguments were passed to the NATURALJOINUSAGE function. The maximum argument count for the function is 1.");
    // control sin envoltorio
    let r = m.run_dax(r#"EVALUATE SUMMARIZECOLUMNS(Productos[Categoria], TREATAS({"Bicicletas"}, Productos[Categoria]), "n", COUNTROWS(Productos))"#).unwrap();
    assert_eq!(r[0].rows, vec![vec![s("Bicicletas"), n(12.0)]]);
}

#[test]
fn externalmeasure_never_resolves() {
    let mut m = model_with(Json::Null);
    let lit = "#Failed to resolve name 'EXTERNALMEASURE'. It is not a valid table, variable, or function name.";
    for q in [
        r#"EVALUATE ROW("v", EXTERNALMEASURE("F3Constant", INTEGER, "F3Remote"))"#,
        r#"EVALUATE ROW("v", EXTERNALMEASURE("F3Constant"))"#,
        r#"EVALUATE ROW("v", EXTERNALMEASURE(1, 2))"#,
        r#"DEFINE MEASURE Productos[F3Local] = EXTERNALMEASURE("F3Constant", INTEGER, "F3Remote") EVALUATE ROW("v", [F3Local])"#,
    ] {
        assert_eq!(err(&mut m, q), lit, "{q}");
    }
    assert_eq!(
        err(&mut m, r#"EVALUATE ROW("v", EXTERNALMEASURE("a", INTEGER, "b", "c"))"#),
        "#Too many arguments were passed to the EXTERNALMEASURE function. The maximum argument count for the function is 3."
    );
}

#[test]
fn externalmeasure_persisted_measure_has_mdxscript_prefix() {
    let case = json!({ "tables": { "Productos": { "columns": [ { "name": "Categoria", "values": ["a"] } ] } }, "relationships": [],
        "measures": { "F3Local": { "home": "Productos", "expression": r#"EXTERNALMEASURE("F3Constant", INTEGER, "F3Remote")"# } } });
    let mut m = Model::from_case(&case).unwrap();
    assert_eq!(err(&mut m, r#"EVALUATE ROW("value", [F3Local])"#), "#MdxScript(Model) (1, 1) Failed to resolve name 'EXTERNALMEASURE'. It is not a valid table, variable, or function name.");
}

const COMPAT: &str = "#The operation cannot be performed because it references an object or property that is unavailable in the current edition of the server or the compatibility level of the database.";
const FNS: [&str; 5] = ["INFO.CALENDARS", "INFO.CALENDARCOLUMNGROUPS", "INFO.CALENDARCOLUMNREFERENCES", "INFO.EXCLUDEDARTIFACTS", "INFO.USERDEFINEDFUNCTIONS"];

#[test]
fn info_new_functions_default_compat_is_unavailable() {
    // 1606: el nivel de la copia medida del modelo de Binam Data (notes/44, "Nivel de compatibilidad")
    let mut m = model_with(Json::Null);
    for f in FNS {
        assert_eq!(err(&mut m, &format!("EVALUATE {f}()")), COMPAT, "{f}");
    }
    let mut m = model_with(json!({ "_compat": 1606 }));
    assert_eq!(err(&mut m, "EVALUATE INFO.CALENDARS()"), COMPAT);
    // EXCLUDEDARTIFACTS exige 1000000
    let mut m = model_with(json!({ "_compat": 1702 }));
    assert_eq!(err(&mut m, "EVALUATE INFO.EXCLUDEDARTIFACTS()"), COMPAT);
    assert!(m.run_dax("EVALUATE INFO.CALENDARS()").is_ok());
}

#[test]
fn info_new_functions_schema_with_no_rows() {
    let mut m = model_with(json!({ "_compat": 1000000 }));
    let want: [(&str, &[&str]); 5] = [
        ("INFO.CALENDARS", &["ID", "TableID", "Name", "Description", "LineageTag", "SourceLineageTag", "ModifiedTime"]),
        ("INFO.CALENDARCOLUMNGROUPS", &["ID", "CalendarID", "TimeUnit", "ModifiedTime"]),
        ("INFO.CALENDARCOLUMNREFERENCES", &["ID", "CalendarColumnGroupID", "ColumnID", "IsPrimaryColumn", "ModifiedTime"]),
        ("INFO.EXCLUDEDARTIFACTS", &["ID", "ObjectID", "ObjectType", "ArtifactType", "Reference"]),
        ("INFO.USERDEFINEDFUNCTIONS", &["ID", "ModelID", "Name", "Description", "Expression", "IsHidden", "State", "ErrorMessage", "ModifiedTime", "StructureModifiedTime", "LineageTag", "SourceLineageTag"]),
    ];
    for (f, cols) in want {
        let r = m.run_dax(&format!("EVALUATE {f}()")).unwrap();
        assert_eq!(r[0].columns, cols.iter().map(|c| format!("[{c}]")).collect::<Vec<_>>(), "{f}");
        assert!(r[0].rows.is_empty(), "{f}: Binam Data no modela esos objetos, 0 filas");
    }
}

#[test]
fn info_new_functions_rows_come_from_model_data() {
    let mut m = model_with(json!({
        "_compat": 1000000,
        "CALENDARS": [ { "TableID": "@t:Productos", "Name": "CalM5" } ],
        "CALENDARCOLUMNGROUPS": [ { "CalendarID": 1137, "TimeUnit": 16 } ],
        "CALENDARCOLUMNREFERENCES": [ { "CalendarColumnGroupID": 1, "ColumnID": "@c:Productos|Categoria", "IsPrimaryColumn": true } ],
        "EXCLUDEDARTIFACTS": [ { "ObjectID": 1, "ObjectType": 1, "ArtifactType": 7, "Reference": "x" } ],
        "USERDEFINEDFUNCTIONS": [ { "ModelID": 1, "Name": "F3Constant", "Expression": "() => 7", "IsHidden": false, "State": 1 } ]
    }));
    let r = m.run_dax("EVALUATE INFO.CALENDARS()").unwrap();
    assert_eq!(r[0].rows.len(), 1);
    assert_eq!(r[0].rows[0][2], s("CalM5"));
    assert!(matches!(r[0].rows[0][1], Value::Num(_)));
    let r = m.run_dax("EVALUATE INFO.CALENDARCOLUMNREFERENCES()").unwrap();
    assert_eq!(r[0].rows[0][3], b(true));
    assert!(matches!(r[0].rows[0][2], Value::Num(_)));
    let r = m.run_dax("EVALUATE INFO.EXCLUDEDARTIFACTS()").unwrap();
    assert_eq!(&r[0].rows[0][1..], &[n(1.0), n(1.0), n(7.0), s("x")]);
    let r = m.run_dax("EVALUATE INFO.USERDEFINEDFUNCTIONS()").unwrap();
    assert_eq!(r[0].rows[0][2], s("F3Constant"));
    assert_eq!(r[0].rows[0][4], s("() => 7"));
    assert_eq!(r[0].rows[0][5], b(false));
    assert_eq!(r[0].rows[0][6], n(1.0));
}

fn model_with_udfs(extra: Json) -> Model {
    model_with(json!({ "_compat": 1000000, "USERDEFINEDFUNCTIONS": extra }))
}

#[test]
fn user_defined_functions_from_the_model_evaluate() {
    // notes/44 A: F3Constant = () => 7, F5Add = (a, b) => a + b
    let mut m = model_with_udfs(json!([
        { "ModelID": 1, "Name": "F3Constant", "Expression": "() => 7", "IsHidden": false, "State": 1 },
        { "ModelID": 1, "Name": "F5Add", "Expression": "(a, b) => a + b", "IsHidden": false, "State": 1 }
    ]));
    let r = m.run_dax(r#"EVALUATE ROW("v", F3Constant())"#).unwrap();
    assert_eq!(r[0].rows, vec![vec![n(7.0)]]);
    let r = m.run_dax(r#"EVALUATE ROW("v", F5Add(2, 3))"#).unwrap();
    assert_eq!(r[0].rows, vec![vec![n(5.0)]]);
    // aridad distinta a la definicion: error
    assert!(m.run_dax(r#"EVALUATE ROW("v", F5Add(2))"#).is_err());
    assert!(m.run_dax(r#"EVALUATE ROW("v", F5Add(1, 2, 3))"#).is_err());
    // una UDF no tapa una funcion integrada
    let r = m.run_dax(r#"EVALUATE ROW("v", ABS(-3))"#).unwrap();
    assert_eq!(r[0].rows, vec![vec![n(3.0)]]);
}

#[test]
fn define_function_in_a_query_evaluates_and_is_scoped() {
    // notes/44 A: DEFINE FUNCTION Fq = (x) => x * 2 EVALUATE ROW("v", Fq(4)) -> 8
    let mut m = model_with(Json::Null);
    let r = m.run_dax("DEFINE FUNCTION Fq = (x) => x * 2 EVALUATE ROW(\"v\", Fq(4))").unwrap();
    assert_eq!(r[0].rows, vec![vec![n(8.0)]]);
    // el binding no sobrevive a la consulta
    assert!(m.run_dax(r#"EVALUATE ROW("v", Fq(4))"#).is_err());
    // parametros con nombres propios y cuerpo compuesto
    let r = m
        .run_dax("DEFINE FUNCTION Dup = (a, b) => a * b + 1 EVALUATE ROW(\"v\", Dup(3, 4))")
        .unwrap();
    assert_eq!(r[0].rows, vec![vec![n(13.0)]]);
    // DEFINE FUNCTION exige lambda
    assert!(m.run_dax("DEFINE FUNCTION Bad = 5 EVALUATE ROW(\"v\", Bad())").is_err());
}

#[test]
fn nameof_components_and_escaping() {
    let mut model = model_with(Json::Null);
    for (expr, expected) in [
        ("NAMEOF('productos')", "'Productos'"),
        ("NAMEOF(Productos[categoria], COLUMN, MINIMALLYESCAPED)", "Categoria"),
        ("NAMEOF(Productos[Categoria], PARENT, UNESCAPED)", "Productos"),
        ("NAMEOF(Productos[Categoria], FULL, MINIMALLYESCAPED)", "Productos[Categoria]"),
    ] {
        let result = model.run_dax(&format!("EVALUATE ROW(\"v\", {expr})")).unwrap();
        assert_eq!(result[0].rows, vec![vec![s(expected)]], "{expr}");
    }
    let result = model.run_dax(r#"DEFINE MEASURE Productos[To]]tal] = 1
        EVALUATE ROW("v", NAMEOF([to]]tal], MEASURE))"#).unwrap();
    assert_eq!(result[0].rows, vec![vec![s("[To]]tal]")]]);
    for expr in [
        "NAMEOF(Productos, PARENT)",
        "NAMEOF(Productos[Categoria], MEASURE)",
        "NAMEOF(Productos[Categoria], FULL, UNESCAPED)",
        "NAMEOF(Productos[Ausente])",
        "NAMEOF(Productos, FULL, OTRO)",
        "NAMEOF(Productos, FULL, ESCAPED, EXTRA)",
    ] {
        assert!(model.run_dax(&format!("EVALUATE ROW(\"v\", {expr})")).is_err(), "{expr}");
    }
}

#[test]
fn funciones_dax_con_tipos_y_argumentos_opcionales() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE FUNCTION Binam.Suma = (a : INT64, b : NUMERIC = 10, c : NUMERIC = 20) => a + b + c
        FUNCTION Binam.Ignora = (x : SCALAR NUMERIC EXPR) => 9
        EVALUATE ROW("hueco", Binam.Suma("3",,2), "final", Binam.Suma(3.5), "diferido", Binam.Ignora("abc"))
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![n(15.0), n(34.0), n(9.0)]]);
    for call in ["Binam.Suma()", "Binam.Suma(1,2,3,4)", "Binam.Suma(\"abc\")"] {
        let query = format!(r#"DEFINE FUNCTION Binam.Suma = (a : INT64, b = 1, c = 2) => a + b + c EVALUATE ROW("v", {call})"#);
        assert!(model.run_dax(&query).is_err(), "{call}");
    }
    assert!(model.run_dax(r#"DEFINE FUNCTION F = (x : NUMERIC EXPR) => x
        EVALUATE ROW("v", F("texto"))"#).is_err());
}

#[test]
fn funciones_dax_usan_el_contexto_segun_el_modo() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE
            FUNCTION Binam.Ahora = (t : TABLE VAL) => COUNTROWS(CALCULATETABLE(t, ALL(Productos)))
            FUNCTION Binam.Luego = (t : TABLE EXPR) => COUNTROWS(CALCULATETABLE(t, ALL(Productos)))
            FUNCTION Binam.Fila = (v : STRING VAL) => IF(v = "Ropa", 1, 0)
            FUNCTION Binam.Col = (c : COLUMNREF) => CONCATENATEX(VALUES(c), c, "")
        EVALUATE ROW(
            "ahora", CALCULATE(Binam.Ahora(Productos), Productos[Categoria] = "Ropa"),
            "luego", CALCULATE(Binam.Luego(Productos), Productos[Categoria] = "Ropa"),
            "filas", SUMX(Productos, Binam.Fila(Productos[Categoria])),
            "referencia", CALCULATE(Binam.Col(Productos[Categoria]), Productos[Categoria] = "Ropa")
        )
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![n(12.0), n(36.0), n(12.0), s("Ropa")]]);
}

#[test]
fn funcion_del_modelo_conserva_la_firma_y_el_alcance() {
    let model = model_with(json!({ "USERDEFINEDFUNCTIONS": [
        {"Name": "Binam.Modelo", "Expression": "(x : NUMERIC = 6) => x * 2"}
    ] }));
    let mut model = Model::from_case(&model.to_case()).unwrap();
    let result = model.run_dax(r#"
        DEFINE FUNCTION Binam.Identidad = (x : EXPR) => VAR valor = 100 RETURN x
        FUNCTION Binam.Tabla = (x : INT64 = 3) => {x}
        EVALUATE VAR valor = 7 RETURN ROW("modelo", Binam.Modelo(), "alcance", Binam.Identidad(valor))
        EVALUATE Binam.Tabla()
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![n(12.0), n(7.0)]]);
    assert_eq!(result[1].rows, vec![vec![n(3.0)]]);
}

#[test]
fn funciones_dax_rechazan_ciclos_en_sus_definiciones() {
    let mut model = model_with(Json::Null);
    for query in [
        "DEFINE FUNCTION F = (x : EXPR) => F(x + x) EVALUATE { F(1) }",
        "DEFINE FUNCTION F = () => G() FUNCTION G = () => F() EVALUATE F()",
        "DEFINE MEASURE Productos[M] = F() FUNCTION F = () => [M] EVALUATE { F() }",
    ] {
        let error = model.run_dax(query).unwrap_err();
        assert!(error.0.contains("recursiva"), "{query}: {error:?}");
    }
    let result = model.run_dax("DEFINE FUNCTION F = (x : EXPR) => x + 1 EVALUATE { F(F(1)) }").unwrap();
    assert_eq!(result[0].rows, vec![vec![n(3.0)]]);
}

#[test]
fn funciones_dax_como_filtros_de_calculate() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE FUNCTION EsRopa = (c : EXPR) => c = "Ropa"
        FUNCTION Ropa = () => FILTER(Productos, Productos[Categoria] = "Ropa")
        FUNCTION Filtra = (t : TABLE EXPR) => CALCULATE(COUNTROWS(Productos), t)
        EVALUATE ROW("tabla", CALCULATE(COUNTROWS(Productos), Ropa()),
                     "parametro", Filtra(Ropa()),
                     "predicado", CALCULATE(COUNTROWS(Productos), EsRopa(Productos[Categoria])))
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![n(12.0), n(12.0), n(12.0)]]);
}

#[test]
fn table_expr_conserva_una_referencia_al_modelo() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE FUNCTION Recibe = (t : TABLEREF) => COUNTROWS(VALUES(t))
        FUNCTION Reenvia = (t : TABLE EXPR) => Recibe(t)
        EVALUATE { Reenvia(Productos) }
    "#).unwrap();
    let expected = model.run_dax("EVALUATE { COUNTROWS(VALUES(Productos)) }").unwrap();
    assert_eq!(result[0].rows, expected[0].rows);
}

#[test]
fn info_calcdependency_incluye_columnas_de_funciones() {
    let mut model = model_with(json!({
        "USERDEFINEDFUNCTIONS": [
            {"Name": "F", "Expression": "() => DISTINCTCOUNT(Productos[Categoria])"}
        ]
    }));
    let result = model.run_dax(r#"
        DEFINE MEASURE Productos[M] = F()
        EVALUATE SELECTCOLUMNS(FILTER(INFO.CALCDEPENDENCY(),
            [OBJECT] = "M" && [REFERENCED_OBJECT_TYPE] = "COLUMN"),
            "columna", [REFERENCED_OBJECT])
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![s("Categoria")]]);
}

#[test]
fn funciones_dax_ven_variables_define_anteriores() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE VAR k = 2
        VAR t = { 1, 2, 3 }
        FUNCTION F = (x : NUMERIC = k) => x * k + COUNTROWS(t)
        EVALUATE VAR k = 100 RETURN ROW("explicito", F(3), "predeterminado", F())
    "#).unwrap();
    assert_eq!(result[0].rows, vec![vec![n(9.0), n(7.0)]]);
    assert!(model.run_dax("DEFINE FUNCTION F = () => k VAR k = 2 EVALUATE { F() }").is_err());
}

#[test]
fn define_function_valida_la_firma_aunque_no_se_use() {
    let mut model = model_with(Json::Null);
    let error = model.run_dax("DEFINE FUNCTION F = (x : INVENTADO) => 1 EVALUATE { 1 }").unwrap_err();
    assert!(error.0.contains("Tipo o modo de parámetro desconocido"));
}

#[test]
fn funciones_dax_conservan_las_filas_del_llamador() {
    let mut model = model_with(Json::Null);
    let result = model.run_dax(r#"
        DEFINE MEASURE Productos[M] = COUNTROWS(Productos)
        FUNCTION F = (x : EXPR) => x
        FUNCTION G = () => [M]
        EVALUATE ROW("argumento", SUMX(Productos, F([M])), "cuerpo", SUMX(Productos, G()),
                     "referencia", SUMX(Productos, [M]))
    "#).unwrap();
    assert_eq!(result[0].rows[0][0], result[0].rows[0][2]);
    assert_eq!(result[0].rows[0][1], result[0].rows[0][2]);
}

#[test]
fn funciones_dax_limitan_la_expansion_sin_recursion() {
    let mut model = model_with(Json::Null);
    let mut query = String::from("DEFINE ");
    for i in 0..18 {
        query.push_str(&format!("FUNCTION F{i} = (x : EXPR) => F{}(x + x) ", i + 1));
    }
    query.push_str("FUNCTION F18 = (x : EXPR) => x EVALUATE ROW(\"v\", F0(1))");
    let error = model.run_dax(&query).unwrap_err();
    assert!(error.0.contains("límite de expansión"));
}
