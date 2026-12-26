//! R.Execute con un R real (D:\R\R-4.6.2 o BINAM_TEST_R_HOME). Solo base R.
use pq_m::lib_script::{run_visual, with_script_policy, Interpreter, Language, ScriptPolicy};
use pq_m::{eval_str, Table, Value};
use std::path::PathBuf;

fn r_home() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BINAM_TEST_R_HOME").map(PathBuf::from) {
        assert!(
            Language::R.executable(&path).is_some(),
            "Falta el intérprete de R en {path:?}"
        );
        return Some(path);
    }
    if cfg!(windows) {
        let path = PathBuf::from(r"D:\R\R-4.6.2");
        if path.exists() {
            assert!(
                Language::R.executable(&path).is_some(),
                "La instalación de R de D: está incompleta"
            );
            return Some(path);
        }
    }
    eprintln!("SKIP R real: falta BINAM_TEST_R_HOME y D:\\R\\R-4.6.2");
    None
}

fn policy(home: PathBuf) -> ScriptPolicy {
    ScriptPolicy {
        r: Interpreter {
            enabled: true,
            home: Some(home),
        },
        ..Default::default()
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('#', "#(#)").replace('"', "\"\""))
}

fn execute(policy: &ScriptPolicy, script: &str, inputs: &str) -> Result<Value, pq_m::MError> {
    let m = format!("R.Execute({}, {inputs})", quoted(script));
    with_script_policy(policy, || eval_str(&m))
}

fn names(table: &Table) -> Vec<&str> {
    table
        .rows
        .iter()
        .map(|row| row[0].as_text().unwrap())
        .collect()
}

fn texts(row: &[Value]) -> Vec<&str> {
    row.iter().map(|v| v.as_text().unwrap()).collect()
}

#[test]
fn r_version_is_detected() {
    let Some(home) = r_home() else { return };
    let version = Language::R.version(&home).expect("versión de R");
    assert!(version.starts_with("Rscript"), "{version}");
}

#[test]
fn r_returns_input_and_frames_sorted_ignoring_case_as_text() {
    let Some(home) = r_home() else { return };
    let result = execute(
        &policy(home),
        "z <- dataset\nz$Double <- z$Qty * 2\nscalar <- 123\nB <- data.frame(Flag = c(TRUE, FALSE))\na <- data.frame(x = 1)\nv <- c(1, 2)\nl <- list(1)\nf <- function() 1",
        "[dataset=#table({\"Qty\", \"Code\", \"Other\"}, {{2, \"001\", null}, {3, \"\", \"a,#(tab)#(lf)ñ\"}})]",
    )
    .unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(table.cols, ["Name", "Value"]);
    assert_eq!(names(&table), ["a", "B", "dataset", "z"]);
    let z = table.rows[3][1].as_table().unwrap();
    assert_eq!(z.cols, ["Qty", "Code", "Other", "Double"]);
    assert_eq!(texts(&z.rows[0]), ["2", "001", "", "4"]);
    assert_eq!(texts(&z.rows[1]), ["3", "", "a,\t\nñ", "6"]);
    assert_eq!(
        texts(&table.rows[1][1].as_table().unwrap().rows[0]),
        ["TRUE"]
    );
    let dataset = table.rows[2][1].as_table().unwrap();
    assert_eq!(dataset.cols, ["Qty", "Code", "Other"]);
    assert_eq!(texts(&dataset.rows[0]), ["2", "001", ""]);
}

#[test]
fn r_values_columns_and_duplicates() {
    let Some(home) = r_home() else { return };
    let result = execute(
        &policy(home),
        "df <- data.frame(a = c(1L, 2L), f = c(1.5, NA), b = c(TRUE, NA), s = c('x', NA),\n  d = as.Date(c('2024-01-02', NA)), stringsAsFactors = FALSE)\n\
         df$fac <- factor(c('u', NA))\n\
         dup <- data.frame(c = 1, c = 2, check.names = FALSE)\n\
         empty <- df[0, ]\n\
         hole <- data.frame(x = c(NA_real_, NA_real_))\n\
         idx <- data.frame(v = 1:2, row.names = c('p', 'q'))",
        "[]",
    )
    .unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(names(&table), ["df", "dup", "empty", "hole", "idx"]);
    let frame = |i: usize| table.rows[i][1].as_table().unwrap();
    assert_eq!(frame(0).cols, ["a", "f", "b", "s", "d", "fac"]);
    assert_eq!(
        texts(&frame(0).rows[0]),
        ["1", "1.5", "TRUE", "x", "2024-01-02", "u"]
    );
    assert_eq!(texts(&frame(0).rows[1]), ["2", "", "", "", "", ""]);
    assert_eq!(frame(1).cols, ["c", "c_1"]);
    assert!(frame(2).rows.is_empty() && frame(2).cols.len() == 6);
    assert_eq!(texts(&frame(3).rows[0]), [""]);
    assert_eq!(frame(4).cols, ["v"]);
    assert_eq!(frame(4).rows.len(), 2);
}

#[test]
fn r_input_dataset_types_and_roundtrip() {
    let Some(home) = r_home() else { return };
    let result = execute(
        &policy(home),
        "info <- data.frame(t = vapply(dataset, function(c) class(c)[1], character(1)), stringsAsFactors = FALSE)\n\
         out <- dataset",
        r#"[dataset=Table.TransformColumnTypes(#table(type table [a=nullable number,s=text,n=number,b=nullable logical],
            {{1,"hello",1.5,true},{null,"world",2.5,null}}),{{"a",Int64.Type}})]"#,
    )
    .unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(names(&table), ["dataset", "info", "out"]);
    let dataset = table.rows[0][1].as_table().unwrap();
    assert_eq!(texts(&dataset.rows[0]), ["1", "hello", "1.5", "TRUE"]);
    assert_eq!(texts(&dataset.rows[1]), ["", "world", "2.5", ""]);
    assert_eq!(table.rows[0][1], table.rows[2][1]);
    let info = table.rows[1][1].as_table().unwrap();
    let classes: Vec<_> = info.rows.iter().map(|r| r[0].as_text().unwrap()).collect();
    assert_eq!(classes, ["numeric", "character", "numeric", "logical"]);
}

#[test]
fn r_numeric_text_precision() {
    let Some(home) = r_home() else { return };
    let result = execute(
        &policy(home),
        "out <- data.frame(a = c(0.1 + 0.2, 1e10, 1e-7, 123456789.123))",
        "[]",
    )
    .unwrap();
    let out = result.as_table().unwrap().rows[0][1].as_table().unwrap();
    eprintln!("{:?}", out.rows);
    assert_eq!(out.rows.len(), 4);
}

#[test]
fn r_reports_user_errors_in_datasource_format() {
    let Some(home) = r_home() else { return };
    let policy = policy(home);
    let m = format!(
        "R.Execute({})",
        quoted("print('A')\nstop('error deliberado')")
    );
    let err = with_script_policy(&policy, || eval_str(&m)).unwrap_err();
    assert_eq!(err.reason, "DataSource.Error");
    assert!(
        err.message.starts_with("ADO.NET: R script error.\n<pi>"),
        "{}",
        err.message
    );
    assert!(err.message.contains("error deliberado"), "{}", err.message);
    assert!(err.message.ends_with("\n</pi>"), "{}", err.message);

    let m = format!("R.Execute({})", quoted("x <- = 1"));
    let err = with_script_policy(&policy, || eval_str(&m)).unwrap_err();
    assert_eq!(err.reason, "DataSource.Error");
    assert!(err.message.contains("unexpected") || err.message.contains("inesperado"), "{}", err.message);

    let m = format!("R.Execute({})", quoted("library(noexistepkg)"));
    let err = with_script_policy(&policy, || eval_str(&m)).unwrap_err();
    assert_eq!(err.reason, "DataSource.Error");
    assert!(err.message.contains("noexistepkg"), "{}", err.message);

    let err = with_script_policy(&policy, || eval_str(r#"R.Execute("")"#)).unwrap_err();
    assert_eq!(err.reason, "Expression.Error");
    assert_eq!(
        err.message,
        "Esta consulta de base de datos nativa no se admite actualmente."
    );
}

#[test]
fn r_policy_off_or_missing_does_not_launch() {
    let Some(home) = r_home() else { return };
    let marker = std::env::temp_dir().join(format!("binam-r-off-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let mut p = policy(home);
    p.r.enabled = false;
    let script = format!(
        "writeLines('x', '{}')",
        marker.to_str().unwrap().replace('\\', "/")
    );
    let err = execute(&p, &script, "[]").unwrap_err();
    assert!(err.message.contains("R está desactivada"), "{err}");
    assert!(!marker.exists());
    // Enabled: the same script does run, proving the marker check is meaningful.
    p.r.enabled = true;
    execute(&p, &script, "[]").unwrap();
    assert!(marker.exists());
    std::fs::remove_file(marker).unwrap();
}

#[test]
fn r_has_clean_environment_and_cleans_workspace() {
    let Some(home) = r_home() else { return };
    let result = execute(
        &policy(home),
        "out <- data.frame(token = nzchar(Sys.getenv('BINAM_SESSION_TOKEN')), cwd = getwd(), stringsAsFactors = FALSE)\n\
         path <- data.frame(n = length(grep('aws|token|secret|key|pass', names(Sys.getenv()), ignore.case = TRUE)))",
        "[]",
    )
    .unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(names(&table), ["out", "path"]);
    let out = table.rows[0][1].as_table().unwrap();
    assert_eq!(out.rows[0][0], Value::Text("FALSE".into()));
    assert!(!std::path::Path::new(out.rows[0][1].as_text().unwrap()).exists());
    let secrets = table.rows[1][1].as_table().unwrap();
    assert_eq!(secrets.rows[0][0], Value::Text("0".into()));
}

#[test]
fn r_timeout_kills_the_process_tree() {
    let Some(home) = r_home() else { return };
    let mut p = policy(home.clone());
    p.timeout_seconds = 2;
    let marker = std::env::temp_dir().join(format!("binam-r-timeout-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let rscript = Language::R.executable(&home).unwrap();
    let rscript = rscript.to_str().unwrap().replace('\\', "/");
    let marker_path = marker.to_str().unwrap().replace('\\', "/");
    let script = format!(
        "writeLines(\"Sys.sleep(4); writeLines('x', '{marker_path}')\", 'child.R')\nsystem2('{rscript}', c('--vanilla', 'child.R'), wait = FALSE)\nSys.sleep(60)"
    );
    let start = std::time::Instant::now();
    let err = execute(&p, &script, "[]").unwrap_err();
    assert!(err.message.contains("tiempo límite"), "{err}");
    assert!(start.elapsed() < std::time::Duration::from_secs(8));
    std::thread::sleep(std::time::Duration::from_secs(7).saturating_sub(start.elapsed()));
    assert!(!marker.exists(), "Un descendiente siguió ejecutándose");
}

#[test]
fn r_enforces_output_cell_limit() {
    let Some(home) = r_home() else { return };
    let err = execute(
        &policy(home),
        "out <- data.frame(col = seq_len(1000001))",
        "[]",
    )
    .unwrap_err();
    assert!(err.message.contains("one million"), "{err}");
}

#[test]
fn r_rejects_unsupported_cells_and_unicode_roundtrip() {
    let Some(home) = r_home() else { return };
    let p = policy(home);
    let err = execute(&p, "out <- data.frame(id = 1:2)\nout$l <- list(1, 2)", "[]").unwrap_err();
    assert_eq!(err.reason, "DataSource.Error");
    let result = execute(&p, "u <- data.frame(t = c('ñandú', '日本語', 'a\"b'))", "[]").unwrap();
    let u = result.as_table().unwrap().rows[0][1].as_table().unwrap();
    assert_eq!(
        u.rows
            .iter()
            .map(|r| r[0].as_text().unwrap())
            .collect::<Vec<_>>(),
        ["ñandú", "日本語", "a\"b"]
    );
}

fn render(
    policy: &ScriptPolicy,
    script: &str,
    dataset: Table,
    w: u32,
    h: u32,
) -> Result<pq_m::lib_script::VisualImage, pq_m::lib_script::VisualError> {
    run_visual(policy, Language::R, script, dataset, w, h, 72)
}

#[test]
fn r_visual_draws_png_with_requested_size() {
    let Some(home) = r_home() else { return };
    let p = policy(home);
    let data = Table::new(
        vec!["a".into(), "b".into()],
        vec![
            vec![Value::Num(1.), Value::Num(2.)],
            vec![Value::Num(2.), Value::Num(4.)],
            vec![Value::Num(3.), Value::Num(1.)],
            vec![Value::Num(3.), Value::Num(1.)],
        ],
    );
    let image = render(&p, "plot(dataset$a, dataset$b)", data.clone(), 320, 200).unwrap();
    assert!(image.png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&image.png[16..20], &320u32.to_be_bytes());
    assert_eq!(&image.png[20..24], &200u32.to_be_bytes());
    // Visible values are printed like Rscript top level; duplicates are removed from dataset.
    let image = render(&p, "plot(1)\nnrow(dataset)", data, 300, 300).unwrap();
    assert!(image.stdout.contains("[1] 3"), "{}", image.stdout);
}

#[test]
fn r_visual_errors_are_clear() {
    let Some(home) = r_home() else { return };
    let p = policy(home);
    let empty = || Table::new(vec![], vec![]);
    let e = render(&p, "x <- 1", empty(), 100, 100).err().unwrap();
    assert_eq!(e.status, 422);
    assert!(
        e.message.contains("no ha producido ninguna imagen"),
        "{}",
        e.message
    );
    let e = render(&p, "stop('fallo visual')", empty(), 100, 100)
        .err()
        .unwrap();
    assert_eq!(e.status, 422);
    assert!(e.stderr.contains("fallo visual") || e.message.contains("fallo visual"));
    let e = render(&p, "plot(1)", empty(), 5000, 100).err().unwrap();
    assert_eq!(e.status, 400);
}
