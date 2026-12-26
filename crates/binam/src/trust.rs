//! Confianza al abrir un proyecto (decision 3 de docs/PLAN-PARIDAD.md) y carpetas de escritura elegidas por el usuario.
//!
//! 1. `external_paths`: recorre las consultas M del proyecto y devuelve las rutas que leen fuera de la carpeta del proyecto
//!    (`File.Contents`, `Folder.Files`, `Folder.Contents`, `Sqlite.Database`, `Sqlite.Tables`; `Csv.Document`, `Excel.Workbook`... leen
//!    siempre a traves de `File.Contents`). Una ruta que no se puede resolver sin ejecutar la consulta se trata como externa.
//!    No se ejecuta nada: es un analisis de texto.
//! 2. `grant_write` / `write_allowed`: en la app de escritorio, `export_pbip` / `export_pbit` / `export_pbix` / `export_model` solo
//!    escriben bajo carpetas que el usuario eligio en el cuadro nativo (Guardar como / Buscar carpeta).

use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

const PATH_FUNCS: &[&str] = &["File.Contents", "Folder.Files", "Folder.Contents", "Sqlite.Database", "Sqlite.Tables"];
const SCRIPT_FUNCS: &[&str] = &["Python.Execute", "R.Execute"];
/// Pueden ejecutar otra función o evaluar texto M: el análisis estático no ve qué ruta alcanzan (`Expression.Evaluate`,
/// `Function.Invoke`, `#shared`). Cualquier consulta que los use se trata como externa y dinámica.
const INDIRECT_FUNCS: &[&str] = &["Expression.Evaluate", "Function.Invoke"];
/// Web.Contents/Web.Headers solo llegan a loopback, pero leer un servicio local también es un acceso que confirmar.
const WEB_FUNCS: &[&str] = &["Web.Contents", "Web.Headers"];
const ODBC_FUNCS: &[&str] = &["Odbc.DataSource", "Odbc.Query", "Odbc.InferOptions"];
const SQL_FUNCS: &[&str] = &["Sql.Database", "Sql.Databases"];
/// Límite de la muestra de texto que se muestra en el diálogo (antes 80: truncaba rutas largas).
const MAX_SHOW: usize = 600;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Id(String),
    Str(String),
    Sym(char),
}

fn lex(m: &str) -> Vec<Tok> {
    use pq_m::parser::Tok as M;
    pq_m::parser::lex(m).unwrap_or_default().into_iter().flat_map(|t| match t {
        M::Id(s) => vec![Tok::Id(s)],
        M::Kw(s) => vec![Tok::Id(s.into())],
        M::Str(s) => vec![Tok::Str(s)],
        M::Sym(s) => s.chars().map(Tok::Sym).collect(),
        M::Num(_) => vec![Tok::Sym('0')],
        M::Eof => vec![],
    }).collect()
}

/// Arguments/expressions end at a `,` or a closing bracket of depth 0 (or the keyword `in`).
fn expr_end(t: &[Tok], from: usize) -> usize {
    let mut depth = 0i32;
    let mut i = from;
    while i < t.len() {
        match &t[i] {
            Tok::Sym('(' | '[' | '{') => depth += 1,
            Tok::Sym(')' | ']' | '}') => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            Tok::Sym(',') if depth == 0 => return i,
            Tok::Id(k) if depth == 0 && k == "in" => return i,
            _ => {}
        }
        i += 1;
    }
    i
}

type Env<'a> = &'a BTreeMap<String, String>;

/// Constant text: literals and names bound to constants, joined by `&` (parentheses allowed). `None` = depends on execution.
fn const_text(t: &[Tok], env: Env) -> Option<String> {
    let mut t = t;
    while t.len() >= 2 && t[0] == Tok::Sym('(') && t[t.len() - 1] == Tok::Sym(')') {
        t = &t[1..t.len() - 1];
    }
    if t.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (k, tok) in t.iter().enumerate() {
        if k % 2 == 1 {
            if *tok != Tok::Sym('&') {
                return None;
            }
            continue;
        }
        match tok {
            // un escape `#(...)` que no se pudo decodificar queda literal: no se puede demostrar la ruta real
            Tok::Str(s) if s.contains("#(") => return None,
            Tok::Str(s) => out.push_str(s),
            Tok::Id(n) => out.push_str(env.get(n)?),
            _ => return None,
        }
    }
    (t.len() % 2 == 1).then_some(out)
}

/// Expresiones dentro de un tipo (`type (expr)`): un tipo no liga nombres por sí mismo.
fn type_exprs<'a>(ty: &'a pq_m::parser::TyX, out: &mut Vec<&'a pq_m::parser::Expr>) {
    use pq_m::parser::TyX::*;
    match ty {
        Name(_) => {}
        Nullable(inner) | List(inner) | TableOf(inner) => type_exprs(inner, out),
        Rec(fields, _) | Table(fields) => fields.iter().for_each(|f| type_exprs(&f.1, out)),
        Func(params, ret) => {
            params.iter().for_each(|p| type_exprs(&p.1, out));
            if let Some(ret) = ret {
                type_exprs(ret, out);
            }
        }
        Expr(e) => out.push(e),
    }
}

/// Un nombre ligado en un ámbito interno nunca se toma por una constante global.
fn remove_shadowed(expr: &pq_m::parser::Expr, env: &mut BTreeMap<String, String>) {
    use pq_m::parser::Expr::*;
    if env.is_empty() {
        return;
    }
    let mut stack = vec![expr];
    while let Some(e) = stack.pop() {
        match e {
            Let(fields, body) => {
                stack.push(body);
                for (name, value) in fields {
                    env.remove(name);
                    stack.push(value);
                }
            }
            Record(fields) => {
                for (name, value) in fields {
                    env.remove(name);
                    stack.push(value);
                }
            }
            Fn(f) => {
                for (name, _) in &f.params {
                    env.remove(name);
                }
                for ty in f.ptys.iter().flatten().chain(&f.ret) {
                    type_exprs(ty, &mut stack);
                }
                stack.push(&f.body);
            }
            Call(f, args) => {
                stack.push(f);
                stack.extend(args);
            }
            List(items) => stack.extend(items),
            Field(a, ..) | Un(_, a) | Error(a) => stack.push(a),
            Range(a, b) | Index(a, b, _) | Bin(_, a, b) | Meta(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            If(a, b, c) => {
                stack.push(a);
                stack.push(b);
                stack.push(c);
            }
            Try(a, b) => {
                stack.push(a);
                stack.extend(b.as_deref());
            }
            As(a, ty) | Is(a, ty) => {
                stack.push(a);
                type_exprs(ty, &mut stack);
            }
            Type(ty) => type_exprs(ty, &mut stack),
            Null | Bool(_) | Num(_) | Str(_) | Id(_) | Incl(_) | Implicit | ImplicitField(..) => {}
        }
    }
}

fn bindings(expr: &pq_m::parser::Expr, env: &mut BTreeMap<String, String>) {
    use pq_m::parser::Expr;
    let Expr::Let(fields, body) = expr else {
        remove_shadowed(expr, env);
        return;
    };
    for (name, _) in fields {
        env.remove(name);
    }
    for (name, value) in fields {
        if let Expr::Str(text) = value {
            if fields.iter().filter(|(other, _)| other == name).count() == 1 {
                env.insert(name.clone(), text.clone());
            }
        }
    }
    for (_, value) in fields {
        remove_shadowed(value, env);
    }
    remove_shadowed(body, env);
}

fn norm(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    let s = out.to_string_lossy().replace("\\\\?\\", "");
    PathBuf::from(if cfg!(windows) { s.to_lowercase() } else { s })
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    PathBuf::from(match s.strip_prefix("\\\\?\\UNC\\") {
        Some(rest) => format!("\\\\{rest}"),
        None => s.trim_start_matches("\\\\?\\").to_string(),
    })
}

/// Canonicaliza el ancestro existente más profundo (resuelve junctions/symlinks) y añade el resto léxicamente.
/// Las comparaciones de rutas no pueden quedarse en la forma escrita: `C:\proyecto\enlace\..\fuera` y un junction
/// dentro de la carpeta pueden apuntar fuera aunque el texto parezca interno.
fn canon_existing(p: &Path) -> PathBuf {
    let mut cur = p.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = vec![];
    while !cur.exists() {
        match cur.file_name() {
            Some(n) => {
                rest.push(n.to_os_string());
                if !cur.pop() {
                    break;
                }
            }
            None => break,
        }
    }
    let mut out = strip_verbatim(std::fs::canonicalize(&cur).unwrap_or(cur));
    for c in rest.iter().rev() {
        out.push(c);
    }
    out
}

fn resolve(p: &str, base: &Path, check_disk: bool) -> PathBuf {
    let pp = Path::new(p.trim());
    let joined = if pp.is_absolute() || pp.has_root() { pp.to_path_buf() } else { base.join(pp) };
    norm(&if check_disk { canon_existing(&joined) } else { joined })
}

/// Muestra de los argumentos de una llamada para el diálogo `(ruta calculada) f(...)`.
fn show_arg(arg: &[Tok]) -> String {
    arg.iter()
        .map(|k| match k {
            Tok::Id(s) => s.clone(),
            Tok::Str(s) => format!("\"{s}\""),
            Tok::Sym(c) => c.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_SHOW)
        .collect()
}

/// Host de una URL `esquema://host[:puerto]/...` en minúsculas, sin usuario ni puerto.
fn url_host(url: &str) -> Option<String> {
    let rest = url.trim().split("://").nth(1)?;
    let hp = rest.split('/').next()?.rsplit('@').next()?;
    if let Some(b) = hp.strip_prefix('[') {
        return b.split(']').next().map(|s| s.to_lowercase());
    }
    hp.split(':').next().map(|s| s.to_lowercase()).filter(|s| !s.is_empty())
}

fn is_loopback_url(url: &str) -> bool {
    let Some(h) = url_host(url) else { return false };
    h == "localhost" || h.ends_with(".localhost") || h.starts_with("127.") || h == "::1" || h == "0:0:0:0:0:0:0:1"
}

/// Cadena de conexión ODBC con `DSN=` (lo que apunta el DSN no se puede comprobar sin el driver).
fn odbc_dsn(cs: &str) -> bool {
    cs.split(';').any(|p| {
        let p = p.trim().to_lowercase();
        p.starts_with("dsn") && p.contains('=')
    })
}

/// Cadena sin `DSN=` que apunta a un archivo o carpeta (Access, Excel, texto, SQLite, FileDSN...).
fn odbc_local_file(cs: &str) -> bool {
    cs.split(';').any(|part| {
        let Some((key, value)) = part.split_once('=') else { return false };
        let value = value.trim().trim_matches(['{', '}']).trim();
        if value.is_empty() {
            return false;
        }
        match key.trim().to_lowercase().as_str() {
            "dbq" | "defaultdir" | "dbpath" | "filedsn" | "systemdb" | "attachdbfilename" => true,
            // también nombran bases de un servidor: solo cuentan si tienen forma de ruta
            "database" | "data source" | "datasource" | "server" => {
                let lower = value.to_lowercase();
                value.starts_with(['\\', '/', '.'])
                    || value.get(1..2) == Some(":")
                    || [".db", ".db3", ".sqlite", ".sqlite3", ".mdb", ".accdb", ".mdf", ".xls", ".xlsx", ".csv"].iter().any(|e| lower.ends_with(e))
            }
            _ => false,
        }
    })
}

/// Partes de una cadena ODBC que dicen a dónde apunta; todo lo demás (usuario, contraseña, claves) no se muestra.
const ODBC_SHOWN: &[&str] = &["driver", "dsn", "filedsn", "server", "database", "data source", "datasource", "dbq", "defaultdir", "dbpath", "systemdb", "attachdbfilename"];

/// Identificador opaco de un origen ODBC: cambia si cambia cualquier parte de la cadena. La clave es aleatoria por proceso,
/// así que no sirve para adivinar una contraseña a partir de lo que se ve en pantalla.
fn odbc_id(text: &str) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    static KEY: std::sync::OnceLock<RandomState> = std::sync::OnceLock::new();
    format!("#{:016x}", KEY.get_or_init(RandomState::new).hash_one(text))
}

/// Lo que se muestra y se confirma de una cadena ODBC: sin credenciales, más su identificador.
fn odbc_show(cs: &str) -> String {
    let parts: Vec<String> = pq_m::odbc_split(cs)
        .into_iter()
        .filter(|(k, _)| ODBC_SHOWN.contains(&k.to_lowercase().as_str()))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let shown: String = parts.join(";").chars().take(MAX_SHOW).collect();
    format!("{shown} {}", odbc_id(cs))
}

fn query_constants(toks: &[(&str, Vec<Tok>, Result<pq_m::parser::Expr, String>)]) -> BTreeMap<String, String> {
    let mut params = BTreeMap::new();
    let mut counts = BTreeMap::new();
    for (name, _, _) in toks {
        *counts.entry(*name).or_insert(0usize) += 1;
    }
    for (n, _, parsed) in toks {
        use pq_m::parser::Expr;
        let value = match parsed {
            Ok(Expr::Meta(value, meta)) if matches!(meta.as_ref(), Expr::Record(fields) if fields.iter().all(|(_, v)| matches!(v, Expr::Bool(_) | Expr::Str(_) | Expr::Num(_) | Expr::Null))) => Some(value.as_ref()),
            Ok(value) => Some(value),
            Err(_) => None,
        };
        if let Some(Expr::Str(text)) = value.filter(|_| counts[n] == 1) {
            params.insert((*n).to_string(), text.clone());
        }
    }
    params
}

/// External paths of the queries `[(name, m)]` against the project folder `root`.
/// Each entry is `{query, function, path, dynamic}`; static paths come normalised as absolute, computed ones as `(ruta calculada) <function>(<texto>)`.
pub fn external_paths(queries: &[(String, String)], root: &Path) -> Vec<Json> {
    external_paths_under(queries, Some(root))
}

fn external_paths_under(queries: &[(String, String)], root: Option<&Path>) -> Vec<Json> {
    let root_abs = root.filter(|p| p.to_str().is_some_and(pq_m::is_local_path))
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map(strip_verbatim);
    let root_n = root_abs.as_deref().map(norm);
    let cwd = std::env::current_dir().unwrap_or_default();
    // the engine resolves relative paths against the process folder, not the project's
    let toks: Vec<_> = queries.iter().map(|(n, m)| (n.as_str(), lex(m), pq_m::parse(m))).collect();
    let params = query_constants(&toks);
    let mut found: Vec<Json> = vec![];
    let mut script_revision = None;
    for (name, t, parsed) in &toks {
        let Ok(expr) = parsed else {
            found.push(json!({
                "query": name, "function": "M", "path": format!("Consulta M sin analizar ({name})"), "dynamic": true,
            }));
            continue;
        };
        let mut env = params.clone();
        bindings(expr, &mut env);
        let mut i = 0;
        while i < t.len() {
            if let Tok::Id(f) = &t[i] {
                let fs = f.as_str();
                let call = matches!(t.get(i + 1), Some(Tok::Sym('(')));
                let arg: &[Tok] = if call {
                    let end = expr_end(t, i + 2);
                    &t[i + 2..end]
                } else {
                    &[]
                };
                let mut item: Option<(String, bool)> = None;
                let relative = PATH_FUNCS.contains(&fs) && call && const_text(arg, &env).is_some_and(|p| {
                    let t = p.trim();
                    // `C:v.csv` es relativa a la carpeta de la unidad; las UNC no son relativas
                    !(t.starts_with(r"\\") || t.starts_with("//")) && !Path::new(t).is_absolute()
                });
                if SCRIPT_FUNCS.contains(&fs) {
                    let revision = script_revision.get_or_insert_with(|| {
                        use std::hash::{Hash, Hasher};
                        let mut hash = std::collections::hash_map::DefaultHasher::new();
                        queries.hash(&mut hash);
                        hash.finish()
                    });
                    item = Some((format!("{fs} ejecuta código (consulta {name}, {revision:016x})"), !call));
                } else if PATH_FUNCS.contains(&fs) {
                    item = if call {
                        match const_text(arg, &env) {
                            Some(p) if !pq_m::is_local_path(&p) || p.trim() != p => Some((p.trim().to_string(), false)),
                            Some(p) => {
                                let abs = resolve(&p, &cwd, root_n.is_some());
                                (!root_n.as_ref().is_some_and(|root| abs.starts_with(root))).then(|| (abs.to_string_lossy().into_owned(), false))
                            }
                            None => Some((format!("(ruta calculada) {fs}({})", show_arg(arg)), true)),
                        }
                    } else {
                        // `let f = File.Contents in f("...")`: el nombre se usa como valor, no se ve la llamada
                        Some((format!("(ruta calculada) {fs}"), true))
                    };
                } else if INDIRECT_FUNCS.contains(&fs) || fs == "#shared" {
                    let txt = if call { format!("({})", show_arg(arg)) } else { String::new() };
                    item = Some((format!("(ruta calculada) {fs}{txt}"), true));
                } else if WEB_FUNCS.contains(&fs) {
                    item = match const_text(arg, &env) {
                        Some(u) => Some((u.trim().to_string(), false)),
                        None => Some((format!("(ruta calculada) {fs}({})", show_arg(arg)), true)),
                    };
                } else if fs == "OData.Feed" {
                    item = match const_text(arg, &env) {
                        Some(u) if is_loopback_url(&u) => Some((u.trim().to_string(), false)),
                        // un OData remoto lo gobierna la política de red, no la confianza de rutas
                        Some(_) => None,
                        None => Some((format!("(ruta calculada) {fs}({})", show_arg(arg)), true)),
                    };
                } else if SQL_FUNCS.contains(&fs) {
                    item = Some(match const_text(arg, &env).and_then(|server| pq_m::sql_origin(&server).ok()) {
                        Some(origin) => (origin, false),
                        None => (format!("(origen SQL calculado) {fs}"), true),
                    });
                } else if ODBC_FUNCS.contains(&fs) {
                    item = match const_text(arg, &env) {
                        Some(cs) if odbc_dsn(&cs) || odbc_local_file(&cs) => Some((odbc_show(&cs), false)),
                        Some(_) => None,
                        // los argumentos pueden llevar la contraseña escrita: no se muestran
                        None => Some((format!("(ruta calculada) {fs} {}", odbc_id(&show_arg(arg))), true)),
                    };
                }
                if let Some((path, dynamic)) = item {
                    let mut e = json!({ "query": name, "function": fs, "path": path, "dynamic": dynamic });
                    if relative {
                        e["relative"] = json!(true);
                    }
                    if !found.contains(&e) {
                        found.push(e);
                    }
                }
            }
            i += 1;
        }
    }
    found
}

/// Lo que el análisis ve en `m` y en las consultas a su alcance, para que el motor rechace cualquier otro origen.
/// `None` = sin límite: hay evaluación indirecta, que el aviso ya muestra como código.
pub(crate) fn source_grant(m: &str, queries: &[(String, String)]) -> Option<pq_m::SourceGrant> {
    let toks: Vec<_> = std::iter::once(("", m))
        .chain(queries.iter().map(|(n, m)| (n.as_str(), m.as_str())))
        .map(|(n, m)| (n, lex(m), pq_m::parse(m)))
        .collect();
    let params = query_constants(&toks);
    let mut grant = pq_m::SourceGrant::new();
    for (_, t, parsed) in &toks {
        // una consulta que no se puede analizar tampoco se ejecuta
        let Ok(expr) = parsed else { continue };
        let mut env = params.clone();
        bindings(expr, &mut env);
        for (i, tok) in t.iter().enumerate() {
            let Tok::Id(f) = tok else { continue };
            if f == "Expression.Evaluate" || f == "#shared" {
                return None;
            }
            if !pq_m::is_source_function(f) {
                continue;
            }
            let origin = matches!(t.get(i + 1), Some(Tok::Sym('(')))
                .then(|| const_text(&t[i + 2..expr_end(t, i + 2)], &env))
                .flatten()
                .filter(|_| !SCRIPT_FUNCS.contains(&f.as_str()));
            let allowed = grant.entry(f.clone()).or_insert_with(|| Some(Default::default()));
            match origin {
                None => *allowed = None,
                Some(origin) => {
                    if let Some(origins) = allowed {
                        origins.insert(origin);
                    }
                }
            }
        }
    }
    Some(grant)
}

/// Cadenas de conexión ODBC escritas en las consultas: `(consulta, cadena)`; `None` si se calcula al ejecutar.
pub(crate) fn odbc_strings(queries: &[(String, String)]) -> Vec<(String, Option<String>)> {
    let toks: Vec<_> = queries.iter().map(|(n, m)| (n.as_str(), lex(m), pq_m::parse(m))).collect();
    let params = query_constants(&toks);
    let mut out = Vec::new();
    for (name, t, parsed) in &toks {
        let Ok(expr) = parsed else {
            continue;
        };
        let mut env = params.clone();
        bindings(expr, &mut env);
        for i in 0..t.len() {
            if matches!(&t[i], Tok::Id(f) if ODBC_FUNCS.contains(&f.as_str())) {
                let cs = matches!(t.get(i + 1), Some(Tok::Sym('('))).then(|| const_text(&t[i + 2..expr_end(t, i + 2)], &env)).flatten();
                out.push((name.to_string(), cs));
            }
        }
    }
    out
}

/// Flat, sorted, unique list of the displayed paths: what the user confirms and what the server compares on confirmation.
pub fn flat(ext: &[Json]) -> Vec<String> {
    let mut v: Vec<String> = ext.iter().filter_map(|e| e["path"].as_str().map(String::from)).collect();
    v.sort();
    v.dedup();
    v
}

/// Project folder of a file or folder given to "Abrir": the folder of the file; for a TMDL folder `X.SemanticModel[/definition]` the folder that contains it.
pub fn project_root(path: &Path) -> PathBuf {
    let mut d = if path.is_dir() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    let low = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if low(&d) == "definition" {
        if let Some(p) = d.parent() {
            d = p.to_path_buf();
        }
    }
    if low(&d).ends_with(".semanticmodel") || low(&d).ends_with(".report") {
        if let Some(p) = d.parent() {
            d = p.to_path_buf();
        }
    }
    d
}

pub(crate) fn has_project_folder(path: &str) -> bool {
    Path::new(path).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("pbip"))
}

/// Decision of `import_pbip`: `None` = nothing to confirm (or already confirmed), `Some(response)` = pending.
pub fn pending(queries: &[(String, String)], path: &str, root: &Path, confirmed: Option<&[String]>) -> Option<Json> {
    pending_with_storage(queries, &Json::Null, path, root, confirmed)
}

pub(crate) fn confirmed_matches(confirmed: Option<&[String]>, want: &[String]) -> bool {
    confirmed.is_some_and(|confirmed| {
        let mut confirmed = confirmed.to_vec();
        confirmed.sort();
        confirmed.dedup();
        confirmed == want
    })
}

pub(crate) fn pending_with_storage(queries: &[(String, String)], meta: &Json, path: &str, root: &Path, confirmed: Option<&[String]>) -> Option<Json> {
    let root = if has_project_folder(path) && !root.as_os_str().is_empty() { Some(root) } else { None };
    let mut ext = external_paths_under(queries, root);
    ext.retain(|entry| {
        let sql = entry["function"].as_str().is_some_and(|f| SQL_FUNCS.contains(&f));
        !sql || (meta.is_object() && !crate::dq::is_table(meta, entry["query"].as_str().unwrap_or("")))
    });
    if ext.is_empty() {
        return None;
    }
    let want = flat(&ext);
    if confirmed_matches(confirmed, &want) {
        return None;
    }
    let executes_code = ext.iter().any(|e| e["function"].as_str().is_some_and(|f| SCRIPT_FUNCS.contains(&f) || INDIRECT_FUNCS.contains(&f) || f == "#shared"));
    let sql = ext.iter().any(|e| e["function"].as_str().is_some_and(|f| SQL_FUNCS.contains(&f)));
    let mut response = json!({
        "ok": false,
        "status": "pending_confirmation",
        "executes_code": executes_code,
        "path": path,
        "root": root.map(Path::to_string_lossy),
        "external": ext,
        "external_paths": want,
        "message": if executes_code {
            "El proyecto ejecuta código. Los scripts pueden ejecutar código arbitrario con tus permisos y acceder a la red. Confirma solo si confías en el proyecto."
        } else if sql {
            "El proyecto contiene orígenes de SQL Server. Confirma para abrirlo. La autorización de red se controla por separado."
        } else {
            "El proyecto accede a los orígenes indicados. Confirma para ejecutar sus consultas."
        }
    });
    let directquery = crate::dq::sources(meta);
    if !directquery.is_empty() {
        response["directquery"] = json!(directquery);
    }
    Some(response)
}

// ---- write grants (desktop app) ----

static GRANTS: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

/// The desktop app turns this on: from then on the export routes write only under folders granted through the native dialog.
/// CLI/browser (and the test suites) leave it off: there the typed path is the user's choice.
pub fn require_write_grants(on: bool) {
    *GRANTS.lock().unwrap_or_else(|e| e.into_inner()) = if on { Some(vec![]) } else { None };
}

/// The user picked `path` in a native dialog: a folder (`is_dir`) or a file (its folder is granted).
pub fn grant_write(path: &Path, is_dir: bool) {
    let d = if is_dir { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    if let Some(g) = GRANTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        g.push(norm(&canon_existing(&strip_verbatim(d))));
    }
}

/// May the server write under `target` (file or folder)? Always true while grants are not required.
pub fn write_allowed(target: &str) -> bool {
    match GRANTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        None => true,
        Some(g) => {
            let t = norm(&canon_existing(&strip_verbatim(PathBuf::from(target.trim()))));
            Path::new(target.trim()).is_absolute() && g.iter().any(|d| t.starts_with(d))
        }
    }
}

#[test]
fn unsafe_path_prefixes_are_classified_without_resolving() {
    for path in [r"\??\UNC\invalid\share", "/??/UNC/invalid/share", r"\\?\UNC\invalid\share"] {
        assert!(!pq_m::is_local_path(path));
        let queries = [("q".into(), format!(r#"File.Contents("{path}")"#))];
        let reads = external_paths(&queries, Path::new("."));
        assert_eq!(reads[0]["path"], path);
    }
}

#[test]
fn source_names_follow_engine_tokens_and_unknown_scopes_require_trust() {
    let root = std::env::current_dir().unwrap();
    let q = |m: &str| [("Ruta".into(), format!(r#""{}/archivo.csv""#, root.display())), ("Datos".into(), m.into())];
    let reads = external_paths(&q(r#"{0..Expression.Evaluate("1")}"#), &root);
    assert_eq!(reads[0]["function"], "Expression.Evaluate");
    let reads = external_paths(&q("let f = (Ruta) => File.Contents(Ruta) in f"), &root);
    assert_eq!(reads[0]["dynamic"], true);
    let reads = external_paths(&q("let Ruta = Text.From(1) in File.Contents(Ruta)"), &root);
    assert_eq!(reads[0]["dynamic"], true);
}

#[test]
fn odbc_strings_that_point_to_local_files_need_trust() {
    let root = std::env::current_dir().unwrap();
    let reads = |cs: &str| external_paths(&[("q".into(), format!(r#"Odbc.DataSource("{cs}")"#))], &root);
    for cs in [
        r"Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\datos\x.accdb",
        r"Driver={SQLite3 ODBC Driver};Database=C:/datos/x.db",
        r"Driver={SQLite3 ODBC Driver};Database=x.sqlite",
        r"Driver={Microsoft Text Driver (*.txt; *.csv)};DefaultDir=C:\datos",
        r"FileDSN=C:\datos\x.dsn",
    ] {
        assert_eq!(reads(cs).len(), 1, "{cs}");
    }
    assert!(reads(r"Driver={ODBC Driver 18 for SQL Server};Server=host\SQLEXPRESS;Database=ventas").is_empty());
}

#[test]
fn odbc_warnings_never_show_credentials() {
    let root = std::env::current_dir().unwrap();
    let path = |m: String| external_paths(&[("q".into(), m)], &root)[0]["path"].as_str().unwrap().to_string();
    let cs = |pwd: &str| format!(r#"Odbc.DataSource("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};UID=ana;PWD={pwd};DBQ=C:\datos\x.accdb")"#);
    let shown = path(cs("s3creto"));
    assert!(shown.contains(r"DBQ=C:\datos\x.accdb"), "{shown}");
    assert!(!shown.contains("s3creto") && !shown.contains("ana"), "{shown}");
    assert_eq!(shown, path(cs("s3creto")));
    assert_ne!(shown, path(cs("otra")));
    let braced = path(cs("{a;Server=s3creto}"));
    assert!(!braced.contains("s3creto"), "{braced}");
    let dynamic = path(r#"let x = Text.From(1) in Odbc.DataSource("PWD=s3creto;DBQ=" & x)"#.into());
    assert!(!dynamic.contains("s3creto"), "{dynamic}");
}

#[test]
fn types_do_not_turn_a_constant_path_into_a_computed_one() {
    let root = std::env::current_dir().unwrap();
    let path = root.join("datos.csv").to_string_lossy().replace('\\', "/");
    let reads = |m: String| external_paths(&[("Datos".into(), m)], &root);
    let normal = format!(r#"let Ruta = "{path}", Origen = Csv.Document(File.Contents(Ruta)), Tipos = Table.TransformColumnTypes(Origen, {{{{"Column1", type text}}}}), F = (x as nullable text) as text => x in Tipos"#);
    assert!(reads(normal).is_empty());
    let hidden = format!(r#"let Ruta = "{path}", T = type ((let f = (Ruta) => File.Contents(Ruta) in f("C:/otro.txt"))) in T"#);
    assert_eq!(reads(hidden)[0]["dynamic"], true);
}

#[test]
fn only_the_sources_found_by_the_analysis_are_granted() {
    let grant = |m: &str| source_grant(m, &[("Ruta".into(), r#""C:/a.csv" meta [IsParameterQuery=true]"#.into())]);
    let only = |path: &str| Some(std::collections::BTreeSet::from([path.to_string()]));
    let g = grant("Csv.Document(File.Contents(Ruta))").unwrap();
    assert_eq!(g["File.Contents"], only("C:/a.csv"));
    assert_eq!(g.len(), 1);
    let g = grant(r#"{OData.Feed("https://a.example/x", null), Python.Execute("print(1)")}"#).unwrap();
    assert_eq!(g["OData.Feed"], only("https://a.example/x"));
    assert_eq!(g["Python.Execute"], None);
    // un origen calculado ya sale en el aviso y no se limita
    assert_eq!(grant("((Ruta) => File.Contents(Ruta))(\"C:/b.csv\")").unwrap()["File.Contents"], None);
    assert!(grant(r#"{0..Expression.Evaluate("1")}"#).is_none());
    assert!(grant("1").unwrap().is_empty());
}

#[test]
fn standalone_files_require_trust_even_for_reads_in_the_same_folder() {
    let root = std::env::current_dir().unwrap();
    let file = root.join("datos.csv");
    let queries = [("Datos".into(), format!(r#"File.Contents("{}")"#, file.display()))];
    for path in ["informe.pbit", "informe.pbix", "informe.binam"] {
        assert!(pending(&queries, path, &root, None).is_some(), "{path}");
    }
    assert!(pending(&queries, "informe.pbip", &root, None).is_none());
}
