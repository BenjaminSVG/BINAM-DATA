use pq_m::lib_script::{run_visual, Language, ScriptPolicy, MAX_VISUAL_ROWS};
use pq_m::Table;

#[test]
fn r_visual_refuses_disabled_policy_and_missing_interpreter() {
    let render = |policy: &ScriptPolicy| {
        run_visual(
            policy,
            Language::R,
            "stop('No debe ejecutarse')",
            Table::new(vec![], vec![]),
            100,
            80,
            72,
        )
        .err()
        .expect("No hay intérprete de R configurado")
    };
    let mut policy = ScriptPolicy::default();
    let disabled = render(&policy);
    assert_eq!(disabled.status, 403);
    assert!(disabled.message.contains("Scripting de R desactivado"));
    assert!(disabled.stdout.is_empty() && disabled.stderr.is_empty());

    policy.r.enabled = true;
    let missing = render(&policy);
    assert_eq!(missing.status, 400);
    assert!(missing
        .message
        .contains("No se encontró el intérprete de R"));
    assert!(missing.stdout.is_empty() && missing.stderr.is_empty());
}

#[test]
fn visual_input_limits_apply_before_interpreter_resolution() {
    let mut policy = ScriptPolicy::default();
    policy.python.enabled = true;
    let error = run_visual(
        &policy,
        Language::Python,
        "",
        Table::new(vec![], vec![vec![]; MAX_VISUAL_ROWS + 1]),
        320,
        240,
        72,
    )
    .err()
    .unwrap();
    assert_eq!(error.status, 400);
    assert!(error.message.contains("150 000 filas"));
}
