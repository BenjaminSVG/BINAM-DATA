use pq_m::{eval_queries, with_cancel, OutboundCancel};
use std::io::Read;
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn cancel_after(cancel: OutboundCancel) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        cancel.cancel();
    })
}

#[test]
fn cancela_m_y_sqlite_sin_plazo() {
    // El plazo se configura por proceso. Este es el único test del binario que lo modifica.
    pq_m::set_timeout_secs(0);
    pq_m::allow_files(true);
    let path = format!("{}/../../oracle/fixtures/t.db", env!("CARGO_MANIFEST_DIR"));
    let sql = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 100000000) select count(*) from c";
    for m in [
        "List.Count(List.Generate(() => 0, each true, each _ + 1))".to_string(),
        "try List.Count(List.Generate(() => 0, each true, each _ + 1)) otherwise -1".into(),
        format!("try Sqlite.Database(\"{path}\", [Query=\"{sql}\"]) otherwise -1"),
    ] {
        let cancel = OutboundCancel::default();
        let timer = cancel_after(cancel.clone());
        let start = Instant::now();
        let result = with_cancel(&cancel, || eval_queries(&m, &[], None));
        timer.join().unwrap();
        assert_eq!(result.unwrap_err().reason, "Evaluation.Cancelled", "{m}");
        assert!(start.elapsed() < Duration::from_secs(2), "{m}");
        assert!(eval_queries("1", &[], None).is_ok());
    }
}

#[test]
fn cancela_http_y_sql_en_una_conexion_sin_respuesta() {
    pq_m::allow_files(true);
    for sql in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let mut policy = pq_m::NetworkPolicy::default();
        policy.allow = true;
        let m = if sql {
            policy.approve_sql_origin(&pq_m::sql_origin(&address.to_string()).unwrap(), true).unwrap();
            format!(r#"Sql.Database("{address}", "db", [Query="SELECT 1"])"#)
        } else {
            format!(r#"Web.Contents("http://{address}/")"#)
        };
        let cancel = OutboundCancel::default();
        let server_cancel = cancel.clone();
        let (done, wait) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("No se abrió la conexión de prueba: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            stream.read_exact(&mut [0]).unwrap();
            server_cancel.cancel();
            let _ = wait.recv_timeout(Duration::from_secs(2));
        });
        let start = Instant::now();
        let result = with_cancel(&cancel, || pq_m::with_network_policy(&policy, || {
            pq_m::with_sql_credentials(
                |_| Some(pq_m::SqlCredentials::new("prueba".into(), "prueba".into())),
                || eval_queries(&m, &[], None),
            )
        }));
        let elapsed = start.elapsed();
        drop(done);
        server.join().unwrap();
        assert_eq!(result.unwrap_err().reason, "Evaluation.Cancelled", "{m}");
        assert!(elapsed < Duration::from_secs(2), "{m}: {elapsed:?}");
    }
}
