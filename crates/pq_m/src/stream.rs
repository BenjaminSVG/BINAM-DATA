//! La consulta que genera «importar un CSV» (leer el archivo, promover encabezados y, si acaso, cambiar tipos),
//! fila a fila y sin construir las tablas intermedias. Usa las mismas funciones que la evaluación normal;
//! ante cualquier cosa fuera de ese molde devuelve `None` y la consulta se evalúa como siempre.

use crate::eval::{call_builtin, check_cancel, current_deadline, eval, set_deadline, with_limits, Env};
use crate::parser::{parse, Expr, TyX};
use crate::ty::{self, Ty};
use crate::value::*;
use std::rc::Rc;

/// Los archivos grandes se reparten entre los núcleos a partir de este tamaño.
const PARALLEL_FROM: usize = if cfg!(test) { 16 } else { 4 << 20 };

/// Nombres de columna y lo acumulado por cada parte, en el orden del archivo.
pub type Streamed<C> = (Vec<String>, Vec<C>);

/// Entrega a `row` cada fila ya convertida. Un archivo grande se lee en varios hilos: cada uno acumula en
/// su propio `C`. Con `None` o con error, lo que se haya acumulado no vale.
pub fn stream_csv<C: Default + Send>(src: &str, queries: &[(String, String)], row: impl Fn(&mut C, Vec<Value>) + Sync) -> Option<Result<Streamed<C>, MError>> {
    let plan = Plan::of(src, queries)?;
    match with_limits(|| plan.run(&row)) {
        Ok(result) => result.map(Ok),
        // cancelar o agotar el tiempo es el resultado; lo demás lo explica mejor la evaluación normal
        Err(e) if matches!(e.reason.as_str(), "Evaluation.Cancelled" | "Evaluation.Timeout") => Some(Err(e)),
        Err(_) => None,
    }
}

struct Plan {
    path: Expr,
    options: Vec<(String, Expr)>,
    promote: Option<Expr>,
    types: Option<(Expr, Option<Expr>)>,
}

/// Un valor escrito en la consulta: evaluarlo no ejecuta nada.
fn literal(e: &Expr) -> bool {
    match e {
        Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::Str(_) => true,
        Expr::Id(n) => ["QuoteStyle.", "CsvStyle.", "TextEncoding."].iter().any(|p| n.starts_with(p)) || (n.ends_with(".Type") && ty::prim(n).is_some()),
        Expr::Type(TyX::Name(n)) => ty::prim(n).is_some(),
        Expr::List(x) => x.iter().all(literal),
        Expr::Record(x) => x.iter().all(|f| literal(&f.1)),
        _ => false,
    }
}

fn call<'a>(e: &'a Expr, name: &str) -> Option<&'a [Expr]> {
    match e {
        Expr::Call(f, args) if matches!(f.as_ref(), Expr::Id(n) if n == name) => Some(args),
        _ => None,
    }
}

impl Plan {
    fn of(src: &str, queries: &[(String, String)]) -> Option<Plan> {
        let Expr::Let(binds, body) = parse(src).ok()? else { return None };
        if !(2..=3).contains(&binds.len()) || !matches!(body.as_ref(), Expr::Id(n) if *n == binds[binds.len() - 1].0) {
            return None;
        }
        // un nombre de paso o de consulta que tape una función o un tipo cambiaría su significado
        let shadows = |n: &str| n.contains('.') && (n.starts_with("Table.") || n.starts_with("Csv.") || n.starts_with("File.") || n.ends_with(".Type") || n.starts_with("QuoteStyle.") || n.starts_with("CsvStyle.") || n.starts_with("TextEncoding."));
        let mut names = std::collections::HashSet::new();
        if binds.iter().any(|b| !names.insert(&b.0) || shadows(&b.0)) || queries.iter().any(|q| shadows(&q.0)) {
            return None;
        }
        let [source, options] = call(&binds[0].1, "Csv.Document")? else { return None };
        let [path @ Expr::Str(_)] = call(source, "File.Contents")? else { return None };
        let Expr::Record(options) = options else { return None };
        if options.iter().any(|(k, v)| !matches!(k.as_str(), "Delimiter" | "Encoding" | "QuoteStyle" | "CsvStyle") || !literal(v)) {
            return None;
        }
        let follows = |a: &Expr, k: usize| matches!(a, Expr::Id(n) if *n == binds[k - 1].0);
        let promote = call(&binds[1].1, "Table.PromoteHeaders")?;
        let promote = match promote {
            [prev] if follows(prev, 1) => None,
            [prev, opts] if follows(prev, 1) && literal(opts) => Some(opts.clone()),
            _ => return None,
        };
        let types = match binds.get(2) {
            None => None,
            Some(b) => match call(&b.1, "Table.TransformColumnTypes")? {
                [prev, specs] if follows(prev, 2) && literal(specs) => Some((specs.clone(), None)),
                [prev, specs, culture] if follows(prev, 2) && literal(specs) && literal(culture) => Some((specs.clone(), Some(culture.clone()))),
                _ => return None,
            },
        };
        Some(Plan { path: path.clone(), options: options.clone(), promote, types })
    }

    fn run<C: Default + Send>(&self, row: &(impl Fn(&mut C, Vec<Value>) + Sync)) -> Result<Option<Streamed<C>>, MError> {
        let env = Env::root();
        let value = |e: &Expr| eval(e, &env);
        // mismas comprobaciones de origen y de acceso a archivos que la evaluación normal
        let bytes = call_builtin("File.Contents", &[value(&self.path)?])?;
        let Value::Binary(bytes) = bytes.strip() else { return Ok(None) };
        let mut options = Vec::new();
        for (k, e) in &self.options {
            options.push((k.clone(), value(e)?));
        }
        let Some(csv) = crate::lib_data::CsvText::open(bytes, &options)? else { return Ok(None) };
        let bytes_len = bytes.len();
        let promote = self.promote.as_ref().map(value).transpose()?;
        let mut specs = Vec::new();
        let mut culture = None;
        if let Some((list, c)) = &self.types {
            let list = value(list)?;
            let list = list.as_list()?;
            let pairs: Vec<Vec<Value>> = if matches!(list.first().map(|x| x.strip()), Some(Value::List(_))) {
                list.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<Result<_, _>>()?
            } else {
                vec![list.to_vec()]
            };
            for pair in pairs {
                let (Some(Value::Text(name)), Some(Value::Type(t))) = (pair.first(), pair.get(1).map(|v| v.strip())) else { return Ok(None) };
                if !matches!(ty::non_nullable(t), Ty::P(_)) {
                    return Ok(None);
                }
                specs.push((name.clone(), (**t).clone()));
            }
            culture = c.as_ref().map(value).transpose()?.filter(|v| matches!(v, Value::Text(_)));
            if c.is_some() && culture.is_none() {
                return Ok(None);
            }
        }

        let threads = if bytes_len < PARALLEL_FROM { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) };
        let mut chunks = if threads > 1 { csv.split(threads) } else { csv.split(1) };
        // el primer trozo debe ser exactamente la cabecera; si no, se lee todo seguido
        let mut header: Vec<Vec<String>> = Vec::new();
        csv.each_row(chunks[0], |cells| {
            header.push(cells);
            Ok(header.len() < 2)
        })?;
        let body_start = if chunks.len() > 1 && header.len() == 1 { 1 } else { 0 };
        if body_start == 0 {
            chunks = vec![csv.whole()];
            header.truncate(1);
        }
        let Some(first) = header.pop() else { return Ok(None) };
        let header = vec![first.into_iter().map(Value::text).collect::<Vec<_>>()];
        let width = header[0].len();
        let table = Table::new((1..=width).map(|i| format!("Column{i}")).collect(), header);
        let Value::Table(table) = crate::lib_table::promote_headers(table, promote.as_ref()) else { return Ok(None) };
        let names = table.cols.clone();
        let mut columns: Vec<(usize, &'static str)> = Vec::new();
        for (name, t) in &specs {
            let (Some(i), Ty::P(base)) = (names.iter().position(|c| c == name), ty::non_nullable(t)) else { return Ok(None) };
            columns.push((i, base));
        }

        // lo que cada hilo necesita de este (los valores de M no cruzan hilos)
        let culture = culture.map(|c| c.as_text().map(str::to_string)).transpose()?;
        let locale = crate::culture::default_name();
        let deadline = current_deadline();
        let share = chunks.len() as u128;
        let cancel = crate::net_policy::current_cancel();
        let convert_chunk = |chunk: &str, mut skip_header: bool| -> Result<(C, u128, u128), MError> {
            let culture = culture.as_ref().map(|c| Value::text(c.clone()));
            let types: Vec<(usize, Ty)> = columns.iter().map(|(i, base)| (*i, Ty::P(base))).collect();
            let (mut out, mut count, mut filled) = (C::default(), 0u128, 0u128);
            csv.each_row(chunk, |mut cells| {
                if std::mem::take(&mut skip_header) {
                    return Ok(true);
                }
                count += 1;
                filled += cells.len() as u128;
                // un archivo trampa (cabecera enorme, filas casi vacías) se corta antes de rellenarlo, no al final;
                // cada hilo responde de su parte del límite y, si salta, decide la evaluación normal
                crate::lib_data::cap_padded(count * width as u128 * share, filled * share)?;
                if count % 4096 == 0 {
                    check_cancel()?;
                }
                cells.resize(width, String::new());
                let mut cells: Vec<Value> = cells.into_iter().map(Value::text).collect();
                for (i, t) in &types {
                    cells[*i] = crate::lib_type::convert(&cells[*i], t, culture.as_ref()).unwrap_or_else(|e| Value::Err(Rc::new(e)));
                }
                row(&mut out, cells);
                Ok(true)
            })?;
            Ok((out, count, filled))
        };
        // un MError lleva valores de M, que no cruzan hilos: basta con su motivo y su mensaje
        let convert_chunk = |chunk: &str, skip_header: bool| convert_chunk(chunk, skip_header).map_err(|e| (e.reason.to_string(), e.message.to_string()));
        let parts = if body_start == 0 {
            vec![convert_chunk(chunks[0], true)]
        } else {
            std::thread::scope(|scope| {
                let workers: Vec<_> = chunks[body_start..].iter().map(|chunk| {
                    let (convert_chunk, locale, cancel) = (&convert_chunk, &locale, cancel.clone());
                    scope.spawn(move || {
                        crate::culture::set_default(locale);
                        set_deadline(deadline);
                        match &cancel {
                            Some(c) => crate::net_policy::with_cancel(c, || convert_chunk(chunk, false)),
                            None => convert_chunk(chunk, false),
                        }
                    })
                }).collect();
                workers.into_iter().map(|w| w.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect::<Vec<_>>()
            })
        };
        let (mut outputs, mut count, mut filled) = (Vec::new(), 0u128, width as u128);
        for part in parts {
            let (out, n, cells) = part.map_err(|(reason, message)| MError::new(&reason, message))?;
            outputs.push(out);
            count += n;
            filled += cells;
        }
        crate::lib_data::cap_padded((count + 1).saturating_mul(width as u128), filled)?;
        Ok(Some((names, outputs)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La lectura fila a fila da exactamente lo mismo que evaluar la consulta entera.
    fn compare(csv: &[u8], tail: &str, streamed: bool) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("binam-stream-{}-{}.csv", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        std::fs::write(&path, csv).unwrap();
        crate::allow_files(true);
        let m = format!("let S = Csv.Document(File.Contents(\"{}\"), [Delimiter=\",\", Encoding=65001, QuoteStyle=QuoteStyle.Csv]), H = Table.PromoteHeaders(S, [PromoteAllScalars=true]){tail}", path.display());
        let got = stream_csv(&m, &[], |rows: &mut Vec<String>, r| rows.push(Value::list(r).show()));
        let normal = crate::eval_queries(&m, &[], None);
        std::fs::remove_file(path).unwrap();
        assert_eq!(got.is_some(), streamed, "{m}");
        if let Some(got) = got {
            let Value::Table(t) = normal.unwrap().0 else { panic!("{m}") };
            let (names, parts) = got.unwrap();
            assert_eq!(names, t.cols, "{m}");
            let rows = parts.concat();
            assert_eq!(rows, t.rows.iter().map(|r| Value::list(r.clone()).show()).collect::<Vec<_>>(), "{m}");
        }
    }

    const TYPES: &str = ", T = Table.TransformColumnTypes(H, {{\"a\", Int64.Type}, {\"b\", type date}}, \"en-US\") in T";

    #[test]
    fn same_result_as_the_full_evaluation() {
        for csv in [
            &b"a,b,c\n1,2024-01-02,x\n2,2024-02-03,\"y,z\"\n"[..],
            b"a,b,c\r\n1,2024-01-02,\"two\nlines\"\r\nno,never,\r\n",
            b"a,b,c\n1\n2,2024-01-02,x,extra,more\n\n,,\n",
            b"\xef\xbb\xbfa,b,a\n1,2024-01-02,x",
            b"a,b,c\n",
            b"a,b,c\n5,3/4/2024,\"unterminated",
        ] {
            compare(csv, " in H", true);
            compare(csv, TYPES, true);
        }
    }

    #[test]
    fn large_files_split_between_threads_keep_every_row_in_order() {
        let mut csv = String::from("a,b,c\n");
        for i in 0..3000 {
            // campos con saltos de línea y comillas, donde no se puede partir
            csv.push_str(&match i % 4 {
                0 => format!("{i},2024-01-02,x\n"),
                1 => format!("{i},2024-01-02,\"one\nand \"\"two\"\"\"\r\n"),
                2 => format!("{i},bad date\n"),
                _ => format!("\"{i}\",2024-05-06,\"a,b\",extra\n\n"),
            });
        }
        compare(csv.as_bytes(), " in H", true);
        compare(csv.as_bytes(), TYPES, true);
        compare(csv.replace('\n', "\r").as_bytes(), TYPES, true);
    }

    #[test]
    fn a_wide_header_with_nearly_empty_rows_is_stopped_before_padding_them() {
        let csv = format!("{}\n{}", vec!["c"; 20_000].join(","), "1\n".repeat(5_000));
        compare(csv.as_bytes(), " in H", false);
    }

    #[test]
    fn repeated_header_names_get_the_same_suffixes_as_always() {
        compare(b"A,A,A,A_1,A\n1,2,3,4,5\n", " in H", true);
        let table = Table::new((1..=5).map(|i| format!("Column{i}")).collect(), vec![["A", "A", "A", "A_1", "A"].iter().map(|s| Value::text(s.to_string())).collect()]);
        let Value::Table(t) = crate::lib_table::promote_headers(table, None) else { panic!() };
        assert_eq!(t.cols, ["A", "A_1", "A_2", "A_1_1", "A_3"]);
    }

    #[test]
    fn anything_unusual_is_left_to_the_normal_evaluation() {
        compare(b"", " in H", false);
        compare(b"x,y\n1,2\n", TYPES, false); // columna que no existe
        compare(b"a,b\n1,2\n", ", T = Table.FirstN(H, 1) in T", false);
        compare(b"a,b\n1,2\n", " in S", false);
        compare(b"a,b\n1,2\n", ", T = Table.TransformColumnTypes(H, {{\"a\", type text}}, Text.Lower(\"EN-US\")) in T", false);
    }
}
