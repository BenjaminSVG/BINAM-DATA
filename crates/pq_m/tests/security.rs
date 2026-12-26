//! Security regressions of the M engine (notes/30-seguridad.md): hostile inputs must fail with an error, never panic, hang
//! or ask for unbounded memory. Own test binary: the file switch and the time limit are process-wide.

use std::panic::{catch_unwind, AssertUnwindSafe};

fn fx(p: &str) -> String {
    format!("{}/../../oracle/formats_fixtures/{p}", env!("CARGO_MANIFEST_DIR")).replace('\u{5c}', "/")
}

fn ev(src: &str) -> Result<String, String> {
    pq_m::allow_files(true);
    pq_m::eval_str(src).map(|v| v.show()).map_err(|e| e.to_string())
}

static LOCS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static PANICS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn count_panics() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|i| {
            if std::thread::current().name().is_some_and(|n| n.starts_with("fuzz_")) || LOCS.lock().map_or(false, |l| l.len() < 8) {
                if let Ok(mut l) = LOCS.lock() {
                    let w = format!("{} {}", i.location().map_or(String::new(), |l| l.to_string()), i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default());
                    if !l.contains(&w) && l.len() < 8 {
                        l.push(w);
                    }
                }
            }
            PANICS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }))
    });
}

fn err_of(src: &str) -> String {
    ev(src).expect_err(src)
}

#[test]
fn unc_and_device_paths_are_refused() {
    let bs = "\u{5c}";
    let unc = [format!("{bs}{bs}127.0.0.1{bs}share{bs}x.csv"), "//127.0.0.1/share/x.csv".to_string(), format!("{bs}{bs}?{bs}C:{bs}Windows{bs}win.ini"), format!("{bs}{bs}.{bs}pipe{bs}x")];
    for p in unc.iter() {
        for f in ["File.Contents", "Folder.Files", "Folder.Contents", "Sqlite.Database"] {
            let e = err_of(&format!("{f}(\"{p}\")"));
            assert!(e.contains("UNC"), "{f} {p}: {e}");
        }
    }
}

#[test]
fn generators_are_capped() {
    for src in [
        "List.Numbers(0, 4e9)",
        "List.Repeat({1, 2, 3}, 4e9)",
        "Text.Repeat(\"abc\", 4e9)",
        "Text.PadStart(\"a\", 4e9)",
        "List.Random(4e9)",
        "List.Dates(#date(2020,1,1), 4e9, #duration(1,0,0,0))",
        "Table.RowCount(Table.Repeat(#table({\"a\"}, {{1}}), 4e9))",
    ] {
        let e = err_of(src);
        assert!(e.contains("protect memory"), "{src}: {e}");
    }
}

#[test]
fn web_contents_rejects_request_smuggling_and_remote_hosts() {
    assert!(err_of("Web.Contents(\"http://127.0.0.1:9/a b\")").contains("Invalid URI"));
    assert!(err_of("Web.Contents(\"http://127.0.0.1:9/x\", [Headers=[#\"X\"=\"a#(cr,lf)GET /evil HTTP/1.1\"]])").contains("Invalid header"));
    assert!(err_of("Web.Contents(\"http://example.com/\")").contains("loopback"));
    assert!(err_of("Web.Contents(\"https://example.com/\")").contains("plain http"));
}

fn bytes(p: &str) -> Vec<u8> {
    std::fs::read(fx(p)).unwrap()
}

/// xorshift: deterministic mutations
fn rng(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn run_all(name: &str, case: &[u8], tag: &str, script: &dyn Fn(&str) -> String, bad: &mut Vec<String>) {
    let p = std::env::temp_dir().join(format!("binam_fuzz_{}_{name}_{tag}.bin", std::process::id()));
    std::fs::write(&p, case).unwrap();
    let src = script(&p.to_string_lossy().replace('\u{5c}', "/"));
    count_panics();
    let before = PANICS.load(std::sync::atomic::Ordering::SeqCst);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = ev(&src);
    }));
    let _ = std::fs::remove_file(&p);
    if PANICS.load(std::sync::atomic::Ordering::SeqCst) != before {
        bad.push(format!("{name}/{tag}"));
    }
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fuzz(name: &str, file: &str, script: &dyn Fn(&str) -> String) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = bytes(file);
    let t0 = std::time::Instant::now();
    let mut bad = vec![];
    // every prefix (coarse) and a few suffixes
    let step = (data.len() / 120).max(1);
    for n in (0..data.len()).step_by(step) {
        run_all(name, &data[..n], &format!("cut{n}"), script, &mut bad);
    }
    // header-ish bytes forced to extreme values, then random flips
    for pos in (0..data.len().min(100)).step_by(1) {
        for v in [0xFFu8, 0x00, 0x80] {
            let mut d = data.clone();
            d[pos] = v;
            run_all(name, &d, &format!("b{pos}_{v}"), script, &mut bad);
        }
    }
    let mut seed = 0x9E37_79B9_7F4A_7C15u64 ^ data.len() as u64;
    for i in 0..50 {
        let mut d = data.clone();
        for _ in 0..1 + rng(&mut seed) % 6 {
            let at = (rng(&mut seed) as usize) % d.len();
            d[at] = rng(&mut seed) as u8;
        }
        run_all(name, &d, &format!("r{i}"), script, &mut bad);
    }
    eprintln!("fuzz {name}: {} cases bad, {:?}", bad.len(), t0.elapsed());
    let locs = LOCS.lock().unwrap().clone();
    eprintln!("{name}: {bad:?} {locs:#?}");
    assert!(bad.is_empty(), "{name}: {} inputs panicked, e.g. {:?}; {:?}", bad.len(), &bad[..bad.len().min(5)], locs);
}

#[test]
fn fuzz_parquet_variants() {
    pq_m::set_timeout_secs(10);
    for f in ["plain.parquet", "dict_snappy.parquet", "gzip.parquet", "zstd.parquet", "v2.parquet", "delta.parquet", "lz4.parquet", "nested.parquet", "multi_rg.parquet"] {
        fuzz(f, f, &|p| format!("Table.ToRows(Parquet.Document(File.Contents(\"{p}\")))"));
    }
}

#[test]
fn fuzz_xls_xlsx_pdf_ods_html_xml() {
    pq_m::set_timeout_secs(10);
    fuzz("xls", "book.xls", &|p| format!("Table.ToRows(Excel.Workbook(File.Contents(\"{p}\"), true){{0}}[Data])"));
    fuzz("xlsx", "book_lo.xlsx", &|p| format!("Table.ToRows(Excel.Workbook(File.Contents(\"{p}\"), true){{0}}[Data])"));
    fuzz("xlsx2", "fmt_dmy.xlsx", &|p| format!("Table.ToRows(Excel.Workbook(File.Contents(\"{p}\"), true){{0}}[Data])"));
    fuzz("ods", "book.ods", &|p| format!("Excel.Workbook(File.Contents(\"{p}\"))"));
    fuzz("pdf", "book.pdf", &|p| format!("Table.ToRows(Pdf.Tables(File.Contents(\"{p}\")){{0}}[Data])"));
    fuzz("html", "page.html", &|p| format!("Table.ToRows(Web.Page(File.Contents(\"{p}\")){{0}}[Data])"));
    fuzz("xml", "doc.xml", &|p| format!("Xml.Tables(File.Contents(\"{p}\"))"));
    fuzz("csv", "q.csv", &|p| format!("Table.ToRows(Csv.Document(File.Contents(\"{p}\")))"));
}

#[test]
fn decompression_bombs_are_bounded() {
    // 1 GiB of zeros gzip-compresses to ~1 MiB: Binary.Decompress must stop instead of allocating it all
    use std::io::Write;
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    let chunk = vec![0u8; 1 << 20];
    for _ in 0..600 {
        z.write_all(&chunk).unwrap();
    }
    let gz = z.finish().unwrap();
    let p = std::env::temp_dir().join(format!("binam_bomb_{}.gz", std::process::id()));
    std::fs::write(&p, &gz).unwrap();
    let r = ev(&format!("Binary.Length(Binary.Decompress(File.Contents(\"{}\"), Compression.GZip))", p.to_string_lossy().replace('\u{5c}', "/")));
    let _ = std::fs::remove_file(&p);
    assert!(r.is_err(), "600 MiB bomb was inflated: {r:?}");
}

#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    let json = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    let r = catch_unwind(AssertUnwindSafe(|| ev(&format!("Json.Document(\"{json}\")"))));
    assert!(r.unwrap().is_err(), "deep JSON must be refused");
    let m = format!("{}1{}", "(".repeat(50_000), ")".repeat(50_000));
    let r = catch_unwind(AssertUnwindSafe(|| ev(&m)));
    assert!(r.unwrap().is_err(), "deep M expression must be refused");
    let neg = format!("{}1", "-".repeat(100_000));
    assert!(catch_unwind(AssertUnwindSafe(|| ev(&neg))).unwrap().is_err(), "deep unary chain must be refused");
    let chain = format!("1{}", "+1".repeat(200_000));
    assert!(ev(&chain).is_err(), "200k chained operators must be refused");
    assert_eq!(ev("1 + 2 * (3 - 1)").unwrap(), "5");
}
