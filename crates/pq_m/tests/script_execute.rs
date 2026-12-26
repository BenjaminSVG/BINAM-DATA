use pq_m::lib_script::{with_script_policy, Interpreter, Language, ScriptPolicy};
use pq_m::{eval_str, Value};
use std::path::PathBuf;

fn python() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BINAM_TEST_PYTHON_HOME").map(PathBuf::from) {
        assert!(
            Language::Python.executable(&path).is_some(),
            "Falta el intérprete de pruebas en {path:?}"
        );
        return Some(path);
    }
    if cfg!(windows) {
        let path = PathBuf::from(r"D:\obi-build\script\venv");
        if path.exists() {
            assert!(
                Language::Python.executable(&path).is_some(),
                "El venv de D: está incompleto"
            );
            return Some(path);
        }
    }
    eprintln!("SKIP Python real: falta BINAM_TEST_PYTHON_HOME y el venv de D:");
    None
}

fn policy(home: PathBuf) -> ScriptPolicy {
    ScriptPolicy {
        python: Interpreter {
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
    let m = format!("Python.Execute({}, {inputs})", quoted(script));
    with_script_policy(policy, || eval_str(&m))
}

#[test]
fn python_returns_input_and_frames_in_name_order_as_text() {
    let Some(home) = python() else { return };
    let result = execute(
        &policy(home),
        "import pandas as pd\nz = dataset.copy()\nz['Double'] = z['Qty'] * 2\nscalar = 123\na = pd.DataFrame({'Flag': [True, False]})",
        "[dataset=#table({\"Qty\", \"Code\", \"Other\"}, {{2, \"001\", null}, {3, \"\", \"a,#(tab)#(lf)ñ\"}})]",
    ).unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(table.cols, ["Name", "Value"]);
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row[0].as_text().unwrap())
            .collect::<Vec<_>>(),
        ["a", "dataset", "z"]
    );
    let z = table.rows[2][1].as_table().unwrap();
    assert_eq!(z.cols, ["Qty", "Code", "Other", "Double"]);
    assert_eq!(
        z.rows[0],
        [
            Value::Text("2".into()),
            Value::Text("001".into()),
            Value::Text("".into()),
            Value::Text("4".into())
        ]
    );
    assert_eq!(
        z.rows[1],
        [
            Value::Text("3".into()),
            Value::Text("".into()),
            Value::Text("a,\t\nñ".into()),
            Value::Text("6".into())
        ]
    );
    assert_eq!(
        table.rows[0][1].as_table().unwrap().rows[0],
        [Value::Text("True".into())]
    );
}

#[test]
fn python_reports_user_errors_and_truncates_logs() {
    let Some(home) = python() else { return };
    let err = execute(
        &policy(home),
        "print('A' * 100000)\nraise RuntimeError('error deliberado')",
        "[]",
    )
    .unwrap_err();
    assert_eq!(err.reason, "DataSource.Error");
    assert!(err
        .message
        .starts_with("ADO.NET: Python script error.\n<pi>RuntimeError: error deliberado\n"));
    assert!(err.message.contains("[registro truncado]") && err.message.len() < 18_000);
}

#[test]
fn policy_default_and_missing_r_do_not_run_an_interpreter() {
    let fake = std::env::temp_dir().join(format!("binam-script-fake-{}", std::process::id()));
    std::fs::create_dir(&fake).unwrap();
    let file = fake.join(if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    });
    std::fs::write(&file, b"Not an executable").unwrap();
    let mut p = policy(fake.clone());
    p.python.enabled = false;
    let err = execute(&p, "raise RuntimeError('must not run')", "[]").unwrap_err();
    assert!(err.message.contains("Python está desactivada"), "{err}");
    p.python.enabled = true;
    let err = execute(&p, "pass", "[]").unwrap_err();
    assert!(err.message.contains("Error de E/S"), "{err}");
    assert!(eval_str("R.Execute(\"stop('must not run')\")")
        .unwrap_err()
        .message
        .contains("R está desactivada"));
    p.r = Interpreter {
        enabled: true,
        home: Some(fake.clone()),
    };
    assert!(
        with_script_policy(&p, || eval_str("R.Execute(\"stop('must not run')\")"))
            .unwrap_err()
            .message
            .contains("No se encontró el intérprete de R")
    );
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(fake).unwrap();
}

#[test]
fn python_has_clean_environment_and_cleans_workspace() {
    let Some(home) = python() else { return };
    // Set on the cargo invocation when available, so parallel tests never mutate the process environment.
    let secret = "BINAM_SESSION_TOKEN";
    let result = execute(&policy(home), &format!(
        "import os\nimport pandas as pd\nout = pd.DataFrame({{'leak': [{secret:?} in os.environ], 'cwd': [os.getcwd()]}})"
    ), "[]").unwrap();
    let table = result.as_table().unwrap();
    let out = table.rows[0][1].as_table().unwrap();
    assert_eq!(out.rows[0][0], Value::Text("False".into()));
    assert!(!std::path::Path::new(out.rows[0][1].as_text().unwrap()).exists());
}

#[test]
fn python_timeout_kills_the_virtual_environment_process() {
    let Some(home) = python() else { return };
    let mut p = policy(home);
    p.timeout_seconds = 2;
    let marker = std::env::temp_dir().join(format!("binam-script-timeout-{}", std::process::id()));
    let destination = format!("{:?}", marker.to_str().unwrap());
    let payload = format!(
        "import time; from pathlib import Path; time.sleep(4); Path({destination}).touch()"
    );
    let child_code = serde_json::to_string(&payload).unwrap();
    let script = format!(
        "import subprocess, sys, time\nsubprocess.Popen([sys.executable, '-I', '-B', '-c', {child_code}])\ntime.sleep(60)"
    );
    let start = std::time::Instant::now();
    let err = execute(&p, &script, "[]").unwrap_err();
    assert!(err.message.contains("tiempo límite"), "{err}");
    assert!(start.elapsed() < std::time::Duration::from_secs(8));
    std::thread::sleep(std::time::Duration::from_secs(5).saturating_sub(start.elapsed()));
    assert!(!marker.exists(), "Un descendiente siguió ejecutándose");
}

#[test]
fn python_se_detiene_al_cancelar_la_consulta() {
    use std::time::{Duration, Instant};

    let Some(home) = python() else { return };
    let mut p = policy(home);
    p.timeout_seconds = 10;
    let root = std::env::temp_dir().join(format!("binam-script-cancel-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let started = root.join("iniciado");
    let finished = root.join("terminado");
    let start_path = serde_json::to_string(started.to_str().unwrap()).unwrap();
    let finish_path = serde_json::to_string(finished.to_str().unwrap()).unwrap();
    let script = format!(
        "from pathlib import Path\nimport time\nPath({start_path}).touch()\ntime.sleep(1)\nPath({finish_path}).touch()"
    );
    let cancel = pq_m::OutboundCancel::default();
    let timer_cancel = cancel.clone();
    let timer = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !started.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let running = started.exists();
        let cancelled_at = Instant::now();
        timer_cancel.cancel();
        (running, cancelled_at)
    });
    let result = pq_m::with_cancel(&cancel, || execute(&p, &script, "[]"));
    let returned_at = Instant::now();
    let (running, cancelled_at) = timer.join().unwrap();
    std::thread::sleep(Duration::from_millis(1200).saturating_sub(cancelled_at.elapsed()));
    let survived = finished.exists();
    std::fs::remove_dir_all(root).unwrap();
    assert!(running, "El intérprete no llegó a ejecutar el script");
    assert_eq!(result.unwrap_err().reason, "Evaluation.Cancelled");
    assert!(returned_at.saturating_duration_since(cancelled_at) < Duration::from_secs(2));
    assert!(!survived, "El script siguió ejecutándose tras cancelar");
}

#[test]
fn python_enforces_output_cell_limit() {
    let Some(home) = python() else { return };
    let err = execute(
        &policy(home),
        "import pandas as pd\nout = pd.DataFrame({'col': range(1_000_001)})",
        "[]",
    )
    .unwrap_err();
    assert!(err.message.contains("one million"), "{err}");
}

#[test]
fn measured_python_frame_names_and_empty_navigation_schema() {
    let Some(home) = python() else { return };
    let policy = policy(home);
    let source = "import pandas as pd, numpy as np\n\
                  zeta = pd.DataFrame({'a':[1,2]})\nalpha = zeta\nBeta = zeta\n\
                  empty = zeta.iloc[:0]\nZed = zeta\n_hid = zeta\n\
                  x = 5\ns = 'str'\nl = []\nd = {}\na = np.array([1])\nseries = zeta['a']";
    let m = format!("Python.Execute({})", quoted(source));
    let result = with_script_policy(&policy, || eval_str(&m)).unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(table.cols, ["Name", "Value"]);
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row[0].as_text().unwrap())
            .collect::<Vec<_>>(),
        ["alpha", "Beta", "empty", "Zed", "zeta", "_hid"]
    );
    assert!(table.rows[2][1].as_table().unwrap().rows.is_empty());

    let m = r#"let Origen = Python.Execute("x = 5") in [Rows = Table.RowCount(Origen), Schema = Table.SelectColumns(Table.Schema(Origen), {"Name","TypeName","IsNullable"})]"#;
    let result = with_script_policy(&policy, || eval_str(m)).unwrap();
    let Value::Record(fields) = result else {
        panic!("Se esperaba un registro, se obtuvo {result:?}");
    };
    assert_eq!(fields[0].1, Value::Num(0.));
    let schema = fields[1].1.as_table().unwrap();
    assert_eq!(
        schema.rows,
        [
            vec![
                Value::Text("Name".into()),
                Value::Text("Text.Type".into()),
                Value::Bool(true)
            ],
            vec![
                Value::Text("Value".into()),
                Value::Text("Table.Type".into()),
                Value::Bool(false)
            ],
        ]
    );
}

#[test]
fn measured_python_values_and_navigator_type_conversion() {
    let Some(home) = python() else { return };
    let policy = policy(home);
    let source = "import pandas as pd\n\
                  df = pd.DataFrame({'a':[1,2], 'float':[1.5,None], 'bool':[True,False],\n\
                  'date':pd.to_datetime(['2024-01-02',None]), 'duration':pd.to_timedelta(['1 days',None]),\n\
                  'category':pd.Categorical(['u',None]), 'hole':[1,None]})\n\
                  dup = pd.DataFrame([[1,2]], columns=['c','c'])\n\
                  default = pd.DataFrame([[1,2]])\n\
                  idx = pd.DataFrame({'v':[1,2]}, index=['p','q'])";
    let m = format!(
        r#"let Origen = Python.Execute({}), df1 = Origen{{[Name="df"]}}[Value],
        Typed = Table.TransformColumnTypes(df1,{{{{"a", Int64.Type}}}})
        in [Frames=Origen, Typed=Typed, Schema=Table.Schema(df1)[TypeName]]"#,
        quoted(source)
    );
    let result = with_script_policy(&policy, || eval_str(&m)).unwrap();
    let Value::Record(fields) = result else {
        panic!("Se esperaba un registro, se obtuvo {result:?}");
    };
    let frame_table = fields[0].1.as_table().unwrap();
    let frame = |i: usize| frame_table.rows[i][1].as_table().unwrap();
    assert_eq!(frame(0).cols, ["0", "1"]);
    assert_eq!(
        frame(1).rows,
        [
            ["1", "1.5", "True", "2024-01-02", "1 days", "u", "1.0"].map(|s| Value::Text(s.into())),
            ["2", "", "False", "", "", "", ""].map(|s| Value::Text(s.into())),
        ]
    );
    assert_eq!(frame(2).cols, ["c", "c_1"]);
    assert_eq!(frame(3).cols, ["v"]);
    let typed = fields[1].1.as_table().unwrap();
    assert_eq!(
        typed.rows.iter().map(|row| &row[0]).collect::<Vec<_>>(),
        [&Value::Num(1.), &Value::Num(2.)]
    );
    assert_eq!(
        fields[2].1.as_list().unwrap().as_slice(),
        vec![Value::Text("Text.Type".into()); 7]
    );
}

#[test]
fn measured_python_input_dtypes_and_returned_dataset() {
    let Some(home) = python() else { return };
    let result = execute(
        &policy(home),
        "import pandas as pd\ninfo = pd.DataFrame([dataset.dtypes.astype(str).tolist() + [str(dataset.b.iloc[1])]])\nout = dataset.copy()",
        r#"[dataset=Table.TransformColumnTypes(#table(type table [a=nullable number,s=text,d=date,n=number,b=nullable logical,f=datetime],
            {{1,"hello",#date(2024,1,2),1.5,true,#datetime(2024,1,2,3,4,5)},
             {null,"world",#date(2024,1,3),2.5,null,#datetime(2024,1,3,3,4,5)}}),{{"a",Int64.Type}})]"#,
    ).unwrap();
    let table = result.as_table().unwrap();
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row[0].as_text().unwrap())
            .collect::<Vec<_>>(),
        ["dataset", "info", "out"]
    );
    let dataset = table.rows[0][1].as_table().unwrap();
    assert_eq!(
        dataset.rows[0],
        [
            "1.0",
            "hello",
            "Microsoft.OleDb.Date",
            "1.5",
            "True",
            "2024-01-02T03:04:05.0000000"
        ]
        .map(|s| Value::Text(s.into()))
    );
    assert_eq!(dataset.rows[1][0], Value::Text(String::new()));
    assert_eq!(dataset.rows[1][4], Value::Text(String::new()));
    assert_eq!(
        table.rows[1][1].as_table().unwrap().rows[0],
        ["float64", "str", "str", "float64", "object", "str", "nan"].map(|s| Value::Text(s.into()))
    );
    assert_eq!(table.rows[0][1], table.rows[2][1]);
}

#[test]
fn measured_python_error_literals() {
    let Some(home) = python() else { return };
    let policy = policy(home);
    for (source, body) in [
        ("raise ValueError('boom')", "ValueError: boom"),
        ("import notamodule_zz", "ModuleNotFoundError: No module named 'notamodule_zz'"),
        ("x = = 1", "  File \"user-script.txt\", line 13\n    x = = 1\n        ^\nSyntaxError: invalid syntax"),
    ] {
        let m = format!("Python.Execute({})", quoted(source));
        let err = with_script_policy(&policy, || eval_str(&m)).unwrap_err();
        assert_eq!(err.reason, "DataSource.Error");
        assert_eq!(err.message, format!("ADO.NET: Python script error.\n<pi>{body}\n</pi>"));
    }
    let err = with_script_policy(&policy, || eval_str(r#"Python.Execute("")"#)).unwrap_err();
    assert_eq!(err.reason, "Expression.Error");
    assert_eq!(
        err.message,
        "Esta consulta de base de datos nativa no se admite actualmente."
    );
}
