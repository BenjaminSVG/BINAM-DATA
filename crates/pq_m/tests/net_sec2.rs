use pq_m::{eval_str, with_network_policy, NetworkPolicy};

fn s(src: &str) -> String {
    eval_str(src).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"))
}

#[test]
fn pending_origins_rotate_instead_of_saturating() {
    let mut policy = NetworkPolicy::default();
    policy.allow = true;
    pq_m::allow_files(true);
    with_network_policy(&policy, || {
        for i in 0..70 {
            let r = s(&format!("Web.Contents(\"https://h{i}.example/\")"));
            assert!(r.contains("Permission.Required"), "{r}");
        }
    });
    let pending = policy.pending_origins();
    assert_eq!(pending.len(), 64);
    assert!(pending.contains(&"https://h69.example".to_string()), "el origen nuevo debe verse");
    assert!(!pending.contains(&"https://h0.example".to_string()), "el mas antiguo rota");
}

#[test]
fn sharepoint_error_never_echoes_userinfo() {
    let r = s("SharePoint.Files(\"https://usuario:secreto@contoso.example/sites/x\")");
    assert!(r.contains("Credentials.Required"), "{r}");
    assert!(!r.contains("secreto") && !r.contains("usuario"), "{r}");
    assert!(r.contains("https://contoso.example/sites/x"), "{r}");
}
