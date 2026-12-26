//! Windows side of lib_odbc: minimal FFI over odbc32.dll (loaded with LoadLibraryW) and the table builders.

use super::*;
use crate::ty;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::OnceLock;

type H = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(m: *mut c_void, name: *const u8) -> *mut c_void;
}

const SQL_HANDLE_ENV: i16 = 1;
const SQL_HANDLE_DBC: i16 = 2;
const SQL_HANDLE_STMT: i16 = 3;
const SQL_NO_DATA: i16 = 100;


macro_rules! api {
    ($($f:ident : fn($($a:ty),*) -> i16;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($f: unsafe extern "system" fn($($a),*) -> i16,)* }
        fn load() -> Result<Api, String> {
            unsafe {
                let name: Vec<u16> = "odbc32.dll".encode_utf16().chain([0]).collect();
                let lib = LoadLibraryW(name.as_ptr());
                if lib.is_null() {
                    return Err("odbc32.dll could not be loaded: the ODBC driver manager is not available on this system.".into());
                }
                Ok(Api { $($f: {
                    let p = GetProcAddress(lib, concat!(stringify!($f), "\0").as_ptr());
                    if p.is_null() { return Err(format!("odbc32.dll does not export {}.", stringify!($f))); }
                    std::mem::transmute::<*mut c_void, unsafe extern "system" fn($($a),*) -> i16>(p)
                },)* })
            }
        }
    };
}

api! {
    SQLAllocHandle: fn(i16, H, *mut H) -> i16;
    SQLFreeHandle: fn(i16, H) -> i16;
    SQLSetEnvAttr: fn(H, i32, *mut c_void, i32) -> i16;
    SQLSetConnectAttrW: fn(H, i32, *mut c_void, i32) -> i16;
    SQLSetStmtAttrW: fn(H, i32, *mut c_void, i32) -> i16;
    SQLDriverConnectW: fn(H, H, *const u16, i16, *mut u16, i16, *mut i16, u16) -> i16;
    SQLDisconnect: fn(H) -> i16;
    SQLExecDirectW: fn(H, *const u16, i32) -> i16;
    SQLNumResultCols: fn(H, *mut i16) -> i16;
    SQLDescribeColW: fn(H, u16, *mut u16, i16, *mut i16, *mut i16, *mut usize, *mut i16, *mut i16) -> i16;
    SQLFetch: fn(H) -> i16;
    SQLGetData: fn(H, u16, i16, *mut c_void, isize, *mut isize) -> i16;
    SQLTablesW: fn(H, *const u16, i16, *const u16, i16, *const u16, i16, *const u16, i16) -> i16;
    SQLGetInfoW: fn(H, u16, *mut c_void, i16, *mut i16) -> i16;
    SQLGetDiagRecW: fn(i16, H, i16, *mut u16, *mut i32, *mut u16, i16, *mut i16) -> i16;
    SQLCancel: fn(H) -> i16;
    SQLDriversW: fn(H, u16, *mut u16, i16, *mut i16, *mut u16, i16, *mut i16) -> i16;
    SQLDataSourcesW: fn(H, u16, *mut u16, i16, *mut i16, *mut u16, i16, *mut i16) -> i16;
}

fn api() -> R<&'static Api> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).as_ref().map_err(|m| MError::new("DataSource.Error", m.clone()))
}

fn ok(r: i16) -> bool {
    r == 0 || r == 1
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn from_w(b: &[u16]) -> String {
    String::from_utf16_lossy(b)
}

/// "ERROR [state] message" for each diagnostic record, joined like the engine does.
fn diag(a: &Api, ht: i16, h: H) -> String {
    let mut out = vec![];
    for rec in 1..=16i16 {
        let (mut st, mut msg, mut native, mut len) = ([0u16; 6], vec![0u16; 2048], 0i32, 0i16);
        let r = unsafe { (a.SQLGetDiagRecW)(ht, h, rec, st.as_mut_ptr(), &mut native, msg.as_mut_ptr(), 2048, &mut len) };
        if !ok(r) {
            break;
        }
        out.push(format!("ERROR [{}] {}", from_w(&st[..5]), from_w(&msg[..(len.max(0) as usize).min(2047)]).trim_end()));
    }
    if out.is_empty() {
        "ERROR [HY000] The ODBC driver reported an error without details.".into()
    } else {
        format!("ODBC: {}", out.join("\r\n"))
    }
}

fn dserr<T>(a: &Api, ht: i16, h: H) -> R<T> {
    err("DataSource.Error", diag(a, ht, h))
}

struct Env<'a> {
    a: &'a Api,
    h: H,
}

impl<'a> Env<'a> {
    fn new() -> R<Env<'static>> {
        let a = api()?;
        let mut h: H = std::ptr::null_mut();
        if !ok(unsafe { (a.SQLAllocHandle)(SQL_HANDLE_ENV, std::ptr::null_mut(), &mut h) }) {
            return err("DataSource.Error", "ODBC: the environment handle could not be allocated.");
        }
        unsafe { (a.SQLSetEnvAttr)(h, 200, 3 as *mut c_void, 0) };
        Ok(Env { a, h })
    }
}

impl Drop for Env<'_> {
    fn drop(&mut self) {
        unsafe { (self.a.SQLFreeHandle)(SQL_HANDLE_ENV, self.h) };
    }
}

pub fn drivers() -> R<(Vec<String>, Vec<(String, String, String)>)> {
    let env = Env::new()?;
    let a = env.a;
    let (mut drv, mut dsn) = (vec![], vec![]);
    let mut dir = 2u16; // SQL_FETCH_FIRST
    loop {
        let (mut d, mut at, mut dl, mut al) = (vec![0u16; 512], vec![0u16; 2048], 0i16, 0i16);
        let r = unsafe { (a.SQLDriversW)(env.h, dir, d.as_mut_ptr(), 512, &mut dl, at.as_mut_ptr(), 2048, &mut al) };
        if !ok(r) {
            break;
        }
        drv.push(from_w(&d[..(dl.max(0) as usize).min(511)]));
        dir = 1;
    }
    for (scope, first) in [("user", 31u16), ("system", 32u16)] {
        let mut dir = first;
        loop {
            let (mut n, mut d, mut nl, mut dl) = (vec![0u16; 256], vec![0u16; 512], 0i16, 0i16);
            let r = unsafe { (a.SQLDataSourcesW)(env.h, dir, n.as_mut_ptr(), 256, &mut nl, d.as_mut_ptr(), 512, &mut dl) };
            if !ok(r) {
                break;
            }
            dsn.push((from_w(&n[..(nl.max(0) as usize).min(255)]), from_w(&d[..(dl.max(0) as usize).min(511)]), scope.to_string()));
            dir = 1;
        }
    }
    Ok((drv, dsn))
}

struct Conn {
    a: &'static Api,
    env: H,
    dbc: H,
    quote: String,
    sep: String,
}

impl Drop for Conn {
    fn drop(&mut self) {
        unsafe {
            (self.a.SQLDisconnect)(self.dbc);
            (self.a.SQLFreeHandle)(SQL_HANDLE_DBC, self.dbc);
            (self.a.SQLFreeHandle)(SQL_HANDLE_ENV, self.env);
        }
    }
}

fn brace(v: &str) -> String {
    if v.contains(|c: char| c == ';' || c == '{' || c == '}' || c == '=') || v.starts_with('{') {
        format!("{{{}}}", v.replace('}', "}}"))
    } else {
        v.to_string()
    }
}

fn limit_secs(user: Option<f64>) -> usize {
    let left = crate::eval::time_left().map(|d| d.as_secs_f64().ceil());
    let s = match (user, left) {
        (Some(u), Some(l)) => u.min(l),
        (Some(u), None) => u,
        (None, Some(l)) => l,
        (None, None) => 0.0,
    };
    if s <= 0.0 && left.is_some() { 1 } else { s.ceil() as usize }
}

impl Conn {
    fn connect(path: &str, props: &[(String, String)], o: &Opts) -> R<Conn> {
        let a = api()?;
        if let Some((_, d)) = props.iter().find(|(k, _)| k == "driver") {
            let want = d.trim_matches(|c| c == '{' || c == '}').trim().to_lowercase();
            let (installed, _) = drivers()?;
            if !installed.iter().any(|x| x.to_lowercase() == want) {
                return err("DataSource.MissingClientLibrary", format!("The property ' Driver' with value '{d}' does not correspond to an installed ODBC driver."));
            }
        }
        crate::net_policy::odbc::validate_hosts(props)?;
        let (uid, pwd) = creds_of(path);
        let mut cs: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
        if !uid.is_empty() {
            cs.push(format!("UID={}", brace(&uid)));
        }
        if !pwd.is_empty() {
            cs.push(format!("PWD={}", brace(&pwd)));
        }
        // sin usuario, los controladores de SQL Server necesitan que se pida la sesión de Windows (como «Windows» en Desktop)
        if uid.is_empty() && pwd.is_empty() && props.iter().any(|(k, v)| k == "driver" && v.to_lowercase().contains("sql server")) {
            cs.push("Trusted_Connection=yes".into());
        }
        let cs = cs.join(";");
        let env = Env::new()?;
        let mut dbc: H = std::ptr::null_mut();
        if !ok(unsafe { (a.SQLAllocHandle)(SQL_HANDLE_DBC, env.h, &mut dbc) }) {
            return dserr(a, SQL_HANDLE_ENV, env.h);
        }
        let env_h = env.h;
        std::mem::forget(env); // ownership moves to Conn
        let mut c = Conn { a, env: env_h, dbc, quote: String::new(), sep: ".".into() };
        unsafe {
            // read-only access mode (a hint: not every driver honours it) and a login timeout bound by the evaluation limit
            (a.SQLSetConnectAttrW)(dbc, 101, 1 as *mut c_void, 0);
            let lt = limit_secs(o.connection_timeout).max(if o.connection_timeout.is_some() { 1 } else { 15 });
            (a.SQLSetConnectAttrW)(dbc, 103, lt as *mut c_void, 0);
        }
        let inp = w(&cs);
        let r = unsafe { (a.SQLDriverConnectW)(dbc, std::ptr::null_mut(), inp.as_ptr(), inp.len() as i16, std::ptr::null_mut(), 0, std::ptr::null_mut(), 0) };
        if !ok(r) {
            let m = diag(a, SQL_HANDLE_DBC, dbc);
            // never let a driver echo the password back
            let m = if pwd.is_empty() { m } else { m.replace(&pwd, "***") };
            std::mem::forget(c); // not connected: free handles without SQLDisconnect
            unsafe {
                (a.SQLFreeHandle)(SQL_HANDLE_DBC, dbc);
                (a.SQLFreeHandle)(SQL_HANDLE_ENV, env_h);
            }
            return err("DataSource.Error", m);
        }
        c.quote = c.info(29).trim().to_string();
        c.sep = { let s = c.info(41); if s.is_empty() { ".".into() } else { s } };
        Ok(c)
    }

    fn info(&self, what: u16) -> String {
        let (mut b, mut n) = (vec![0u16; 128], 0i16);
        let r = unsafe { (self.a.SQLGetInfoW)(self.dbc, what, b.as_mut_ptr() as *mut c_void, 256, &mut n) };
        if !ok(r) {
            return String::new();
        }
        from_w(&b[..((n.max(0) as usize) / 2).min(127)])
    }

    fn stmt(&self) -> R<Stmt<'_>> {
        let mut h: H = std::ptr::null_mut();
        if !ok(unsafe { (self.a.SQLAllocHandle)(SQL_HANDLE_STMT, self.dbc, &mut h) }) {
            return dserr(self.a, SQL_HANDLE_DBC, self.dbc);
        }
        Ok(Stmt { c: self, h })
    }

    fn q(&self, s: &str) -> String {
        if self.quote.is_empty() {
            s.to_string()
        } else {
            format!("{0}{1}{0}", self.quote, s.replace(&self.quote, &format!("{0}{0}", self.quote)))
        }
    }

    /// Name as the engine shows it: `catalog` + separator + `schema`.`table` (each part quoted with the driver's quote character).
    fn full_name(&self, cat: &Option<String>, sch: &Option<String>, tab: &str) -> String {
        let mut s = String::new();
        if let Some(c) = cat.as_ref().filter(|c| !c.is_empty()) {
            s += &self.q(c);
            s += &self.sep;
        }
        if let Some(c) = sch.as_ref().filter(|c| !c.is_empty()) {
            s += &self.q(c);
            s += ".";
        }
        s + &self.q(tab)
    }

    fn short_name(&self, sch: &Option<String>, tab: &str) -> String {
        match sch.as_ref().filter(|c| !c.is_empty()) {
            Some(c) => format!("{}.{}", self.q(c), self.q(tab)),
            None => self.q(tab),
        }
    }
}

struct Stmt<'a> {
    c: &'a Conn,
    h: H,
}

impl Drop for Stmt<'_> {
    fn drop(&mut self) {
        unsafe { (self.c.a.SQLFreeHandle)(SQL_HANDLE_STMT, self.h) };
    }
}

struct Col {
    name: String,
    ty: i16,
    nullable: bool,
}

type Row = Vec<Option<String>>;

impl Stmt<'_> {
    fn fail<T>(&self) -> R<T> {
        dserr(self.c.a, SQL_HANDLE_STMT, self.h)
    }

    fn interruptible<T>(&self, left: Option<std::time::Duration>, run: impl FnOnce() -> R<T>) -> R<T> {
        let (handle, cancel) = (self.h as usize, self.c.a.SQLCancel);
        crate::eval::interruptible(left, move || {
            unsafe { cancel(handle as H) };
        }, run)
    }

    /// Run `sql` with the time limit: the query timeout attribute (a driver may refuse it) and a watchdog that cancels the statement.
    fn exec<T>(&self, sql: &str, o: &Opts, read: impl FnOnce() -> R<T>) -> R<T> {
        let a = self.c.a;
        let secs = limit_secs(o.command_timeout);
        if o.command_timeout.is_some() {
            // asked by the user: a driver that cannot do it fails, like in the engine (measured: HYC00 with the Text and Access drivers)
            if !ok(unsafe { (a.SQLSetStmtAttrW)(self.h, 0, secs.max(1) as *mut c_void, 0) }) {
                return self.fail();
            }
        } else if secs > 0 {
            unsafe { (a.SQLSetStmtAttrW)(self.h, 0, secs as *mut c_void, 0) };
        }
        let evaluation_left = crate::eval::time_left();
        let driver_limit = std::time::Duration::from_secs((secs as u64).saturating_add(1));
        let driver_limits_exec = secs > 0 && evaluation_left.map_or(true, |left| driver_limit < left);
        let exec_left = if driver_limits_exec { Some(driver_limit) } else { evaluation_left };
        let t = w(sql);
        let executed = self.interruptible(exec_left, || {
            let r = unsafe { (a.SQLExecDirectW)(self.h, t.as_ptr(), t.len() as i32) };
            if !ok(r) && r != SQL_NO_DATA {
                return self.fail();
            }
            Ok(())
        });
        executed.map_err(|error| {
            if driver_limits_exec && error.reason == "Evaluation.Timeout" {
                MError::new("Evaluation.Timeout", format!("ODBC: CommandTimeout ({secs} s) expired while executing the statement."))
            } else {
                error
            }
        })?;
        self.interruptible(crate::eval::time_left(), read)
    }

    fn cols(&self) -> R<Vec<Col>> {
        let a = self.c.a;
        let mut n = 0i16;
        if !ok(unsafe { (a.SQLNumResultCols)(self.h, &mut n) }) {
            return self.fail();
        }
        let mut cols = vec![];
        for i in 1..=n.max(0) as u16 {
            let (mut name, mut nl, mut ty, mut size, mut dig, mut nul) = (vec![0u16; 512], 0i16, 0i16, 0usize, 0i16, 0i16);
            if !ok(unsafe { (a.SQLDescribeColW)(self.h, i, name.as_mut_ptr(), 512, &mut nl, &mut ty, &mut size, &mut dig, &mut nul) }) {
                return self.fail();
            }
            cols.push(Col { name: from_w(&name[..(nl.max(0) as usize).min(511)]), ty, nullable: nul != 0 });
        }
        Ok(cols)
    }

    fn text(&self, col: u16) -> R<Option<String>> {
        let a = self.c.a;
        let mut out: Vec<u16> = vec![];
        let mut buf = vec![0u16; 4096];
        loop {
            let mut ind = 0isize;
            let r = unsafe { (a.SQLGetData)(self.h, col, -8, buf.as_mut_ptr() as *mut c_void, 8192, &mut ind) };
            if r == SQL_NO_DATA {
                break;
            }
            if !ok(r) {
                return self.fail();
            }
            if ind == -1 {
                return Ok(None);
            }
            let max = 4095usize;
            let n = if ind < 0 || ind as usize / 2 > max { max } else { ind as usize / 2 };
            out.extend_from_slice(&buf[..n]);
            if r == 0 {
                break;
            }
        }
        Ok(Some(from_w(&out)))
    }

    fn binary(&self, col: u16) -> R<Option<Vec<u8>>> {
        let a = self.c.a;
        let (mut out, mut buf) = (vec![], vec![0u8; 8192]);
        let mut first = true;
        loop {
            let mut ind = 0isize;
            let r = unsafe { (a.SQLGetData)(self.h, col, -2, buf.as_mut_ptr() as *mut c_void, 8192, &mut ind) };
            if r == SQL_NO_DATA {
                break;
            }
            if !ok(r) {
                return self.fail();
            }
            if ind == -1 {
                return Ok(if first { None } else { Some(out) });
            }
            first = false;
            let n = if ind < 0 || ind as usize > 8192 { 8192 } else { ind as usize };
            out.extend_from_slice(&buf[..n]);
            if r == 0 {
                break;
            }
        }
        Ok(Some(out))
    }

    fn fixed<T: Default + Copy>(&self, col: u16, ctype: i16) -> R<Option<T>> {
        let mut v = T::default();
        let mut ind = 0isize;
        let r = unsafe { (self.c.a.SQLGetData)(self.h, col, ctype, &mut v as *mut T as *mut c_void, std::mem::size_of::<T>() as isize, &mut ind) };
        if !ok(r) {
            return self.fail();
        }
        Ok(if ind == -1 { None } else { Some(v) })
    }

    fn value(&self, i: usize, c: &Col) -> R<Value> {
        let col = (i + 1) as u16;
        let days = |y: i64, m: i64, d: i64| crate::lib_date::days_from_civil(y, m, d);
        Ok(match c.ty {
            -7 => self.fixed::<u8>(col, -7)?.map_or(Value::Null, |v| Value::Bool(v != 0)),
            -6 | 5 | 4 | -5 => self.fixed::<i64>(col, -25)?.map_or(Value::Null, |v| Value::Num(v as f64)),
            6 | 7 | 8 | 2 | 3 => self.fixed::<f64>(col, 8)?.map_or(Value::Null, Value::Num),
            91 => self.fixed::<[i16; 3]>(col, 91)?.map_or(Value::Null, |d| Value::Date(days(d[0] as i64, d[1] as i64, d[2] as i64))),
            92 => self.fixed::<[i16; 3]>(col, 92)?.map_or(Value::Null, |t| Value::Time(t[0] as f64 * 3600.0 + t[1] as f64 * 60.0 + t[2] as f64)),
            93 | 11 => self.fixed::<[i16; 8]>(col, 93)?.map_or(Value::Null, |t| {
                let frac = (t[6] as u16 as u32 as f64 + (t[7] as u16 as f64) * 65536.0) / 1e9;
                Value::DateTime(crate::lib_date::mk(days(t[0] as i64, t[1] as i64, t[2] as i64), t[3] as f64 * 3600.0 + t[4] as f64 * 60.0 + t[5] as f64 + frac))
            }),
            -2 | -3 | -4 => self.binary(col)?.map_or(Value::Null, |b| Value::Binary(Rc::new(b))),
            _ => self.text(col)?.map_or(Value::Null, Value::text),
        })
    }

    /// All rows of the result as a typed table; `limit` rows at most (None = no limit), `Err("too large")` beyond.
    fn table(&self, limit: Option<usize>) -> R<Table> {
        let cols = self.cols()?;
        let mut rows: Vec<Vec<Value>> = vec![];
        loop {
            crate::eval::check_deadline()?;
            let r = unsafe { (self.c.a.SQLFetch)(self.h) };
            if r == SQL_NO_DATA {
                break;
            }
            if !ok(r) {
                return self.fail();
            }
            if limit.is_some_and(|l| rows.len() >= l) {
                return err("DataSource.Error", "too large");
            }
            rows.push(cols.iter().enumerate().map(|(i, c)| self.value(i, c)).collect::<R<Vec<_>>>()?);
        }
        let mut t = Table::new(cols.iter().map(|c| c.name.clone()).collect(), rows);
        t.types = cols
            .iter()
            .map(|c| {
                let n = match c.ty {
                    -7 => "logical",
                    -6 => "Byte",
                    5 => "Int16",
                    4 => "Int32",
                    -5 => "Int64",
                    7 => "Single",
                    6 | 8 => "Double",
                    2 | 3 => "Decimal",
                    91 => "date",
                    92 => "time",
                    93 | 11 => "datetime",
                    -2 | -3 | -4 => "binary",
                    _ => "text",
                };
                let t = ty::prim(n).unwrap();
                if c.nullable { ty::nullable(t) } else { t }
            })
            .collect();
        Ok(t)
    }

    /// Rows of text of the result set (catalog functions).
    fn text_rows(&self) -> R<Vec<Row>> {
        let n = self.cols()?.len();
        let mut out = vec![];
        loop {
            crate::eval::check_deadline()?;
            let r = unsafe { (self.c.a.SQLFetch)(self.h) };
            if r == SQL_NO_DATA {
                break;
            }
            if !ok(r) {
                return self.fail();
            }
            out.push((0..n).map(|i| self.text((i + 1) as u16)).collect::<R<Row>>()?);
        }
        Ok(out)
    }
}

type Tab = (Option<String>, Option<String>, String, String, Option<String>); // catalog, schema, name, type, remarks

impl Conn {
    /// SQLTables with a catalog filter (None = all) and the table types the navigation shows.
    fn tables(&self, cat: Option<&str>) -> R<Vec<Tab>> {
        let s = self.stmt()?;
        let ty = w("TABLE,VIEW");
        let catw = cat.map(w);
        let (cp, cl) = catw.as_ref().map_or((std::ptr::null(), 0), |c| (c.as_ptr(), c.len() as i16));
        s.interruptible(crate::eval::time_left(), || {
            let r = unsafe { (self.a.SQLTablesW)(s.h, cp, cl, std::ptr::null(), 0, std::ptr::null(), 0, ty.as_ptr(), ty.len() as i16) };
            if !ok(r) {
                return s.fail();
            }
            let nz = |x: &Option<String>| x.clone().filter(|v| !v.is_empty());
            Ok(s.text_rows()?.into_iter().map(|r| (nz(&r[0]), nz(&r[1]), r[2].clone().unwrap_or_default(), r[3].clone().unwrap_or_default(), nz(&r[4]))).collect())
        })
    }

    fn catalogs(&self) -> R<Vec<String>> {
        let s = self.stmt()?;
        let (c, e) = (w("%"), w(""));
        s.interruptible(crate::eval::time_left(), || {
            let r = unsafe { (self.a.SQLTablesW)(s.h, c.as_ptr(), 1, e.as_ptr(), 0, e.as_ptr(), 0, std::ptr::null(), 0) };
            if !ok(r) {
                return s.fail();
            }
            Ok(s.text_rows()?.into_iter().filter_map(|r| r[0].clone()).filter(|c| !c.is_empty()).collect())
        })
    }

    /// Reads a table with the qualified name first and the plain one when the driver refuses it.
    fn read_table(&self, t: &Tab, o: &Opts, limit: Option<usize>) -> R<Table> {
        let go = |name: String| -> R<Table> {
            let s = self.stmt()?;
            s.exec(&format!("SELECT * FROM {name}"), o, || s.table(limit))
        };
        match go(self.full_name(&t.0, &t.1, &t.2)) {
            Err(e) if e.reason == "DataSource.Error" && e.message.starts_with("ODBC:") => go(self.short_name(&t.1, &t.2)),
            r => r,
        }
    }
}

fn kind_of(t: &str) -> &'static str {
    if t.eq_ignore_ascii_case("VIEW") { "View" } else { "Table" }
}

fn nav_budget() -> usize {
    crate::lib_conn::nav_rows_budget()
}

fn opt_text(s: &Option<String>) -> Value {
    s.as_ref().map_or(Value::Null, |v| Value::text(v.clone()))
}

pub fn source(path: &str, props: &[(String, String)], o: &Opts) -> R<Value> {
    let c = Conn::connect(path, props, o)?;
    let (text, table) = (|| ty::prim("text").unwrap(), || ty::prim("table").unwrap());
    // the engine loads each table lazily; here every table is read when the navigation table is built, within a row budget shared by all of them
    let mut budget = nav_budget();
    let data = |t: &Tab, budget: &mut usize| -> Value {
        match c.read_table(t, o, Some(*budget)) {
            Ok(tb) => {
                *budget = budget.saturating_sub(tb.rows.len());
                Value::Table(Rc::new(tb))
            }
            Err(e) if e.message == "too large" => Value::Err(Rc::new(MError::new("DataSource.Error", format!("Binam Data does not preload tables that big in a navigation table (limit {} rows in total, BINAM_NAV_ROWS). Use Odbc.Query(connection, \"SELECT ... FROM {}\") to read it.", nav_budget(), t.2)))),
            Err(e) => Value::Err(Rc::new(e)),
        }
    };
    if o.hier {
        let mut rows = vec![];
        for cat in c.catalogs()? {
            let tabs = c.tables(Some(&cat))?;
            let sub: Vec<Vec<Value>> = tabs.iter().map(|t| vec![Value::text(t.2.clone()), opt_text(&t.4), data(t, &mut budget), Value::text(kind_of(&t.3))]).collect();
            let mut st = Table::new(vec!["Name".into(), "Description".into(), "Data".into(), "Kind".into()], sub);
            st.types = vec![text(), ty::nullable(text()), table(), text()];
            rows.push(vec![Value::text(cat), Value::Null, Value::Table(Rc::new(st)), Value::text("Database")]);
        }
        let mut t = Table::new(vec!["Name".into(), "Description".into(), "Data".into(), "Kind".into()], rows);
        t.types = vec![text(), ty::nullable(text()), table(), text()];
        return Ok(Value::Table(Rc::new(t)));
    }
    let tabs = c.tables(None)?;
    let rows: Vec<Vec<Value>> = tabs
        .iter()
        .map(|t| vec![Value::text(c.full_name(&t.0, &t.1, &t.2)), Value::text(t.2.clone()), opt_text(&t.1), opt_text(&t.0), opt_text(&t.4), data(t, &mut budget), Value::text(kind_of(&t.3))])
        .collect();
    let mut t = Table::new(["Name", "Item", "Schema", "Catalog", "Description", "Data", "Kind"].iter().map(|s| s.to_string()).collect(), rows);
    t.types = vec![text(), text(), ty::nullable(text()), ty::nullable(text()), ty::nullable(text()), table(), text()];
    Ok(Value::Table(Rc::new(t)))
}

pub fn query(path: &str, props: &[(String, String)], sql: &str, o: &Opts) -> R<Value> {
    let c = Conn::connect(path, props, o)?;
    let s = c.stmt()?;
    Ok(Value::Table(Rc::new(s.exec(sql, o, || s.table(None))?)))
}

pub fn infer(path: &str, props: &[(String, String)], o: &Opts) -> R<Value> {
    let c = Conn::connect(path, props, o)?;
    let Some(t) = c.tables(None)?.into_iter().next() else {
        return err("Expression.Error", "Cannot find any table or view in this ODBC data source.");
    };
    let (full, short) = (c.full_name(&t.0, &t.1, &t.2), c.short_name(&t.1, &t.2));
    let tries = |sql: &dyn Fn(&str) -> String| -> bool { [&full, &short].iter().any(|n| c.stmt().and_then(|s| s.exec(&sql(n), o, || Ok(()))).is_ok()) };
    let kind = if tries(&|n| format!("SELECT TOP 1 * FROM {n}")) {
        1.0
    } else if tries(&|n| format!("SELECT * FROM {n} LIMIT 1")) {
        2.0
    } else if tries(&|n| format!("SELECT * FROM {n} FETCH FIRST 1 ROWS ONLY")) {
        4.0
    } else {
        0.0
    };
    Ok(Value::record(vec![("SqlCapabilities".into(), Value::record(vec![("LimitClauseKind".into(), Value::Num(kind))]))]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use std::time::Duration;

    #[test]
    fn command_timeout_does_not_cover_reading_rows() {
        unsafe extern "system" fn set_attr(_: H, _: i32, _: *mut c_void, _: i32) -> i16 { 0 }
        unsafe extern "system" fn execute(_: H, _: *const u16, _: i32) -> i16 { 0 }
        unsafe extern "system" fn cancel(_: H) -> i16 { 0 }
        unsafe extern "system" fn free_handle(_: i16, _: H) -> i16 { 0 }

        static TEST_API: OnceLock<Api> = OnceLock::new();
        let a = TEST_API.get_or_init(|| Api {
            SQLSetStmtAttrW: set_attr,
            SQLExecDirectW: execute,
            SQLCancel: cancel,
            SQLDisconnect: cancel,
            SQLFreeHandle: free_handle,
            ..load().expect("Windows ODBC driver manager")
        });
        let conn = Conn { a, env: null_mut(), dbc: null_mut(), quote: String::new(), sep: String::new() };
        let stmt = Stmt { c: &conn, h: null_mut() };
        let opts = Opts { command_timeout: Some(1.0), ..Opts::default() };
        let rows = stmt.exec("select 1", &opts, || {
            // Exceed the execution watchdog's one-second grace period as well.
            std::thread::sleep(Duration::from_millis(2250));
            Ok(vec![1])
        }).unwrap();
        assert_eq!(rows, vec![1]);
    }
}
