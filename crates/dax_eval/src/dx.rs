//! Calls the engine always rejects, with the literal errors measured in Desktop 2.160 (notes/44-medicion-dax-m.md, seccion A):
//! NATURALJOINUSAGE (in a query even as a SUMMARIZECOLUMNS value filter), EXTERNALMEASURE (needs a remote connection Binam Data does not have)
//! and a ROLLUPISSUBTOTAL whose second argument is not a column reference. Positions ("Query (1, n)") are left out, as for the other errors here.

use super::*;

pub(crate) const EXTERNALMEASURE_UNRESOLVED: &str = "Failed to resolve name 'EXTERNALMEASURE'. It is not a valid table, variable, or function name.";

/// `Err` when the engine rejects the call `f(args)` (f upper-case) whatever the surrounding expression is.
pub(crate) fn reject(f: &str, args: &[Expr]) -> R<()> {
    match f {
        "NATURALJOINUSAGE" => match args.len() {
            0 => dax_err("Too few arguments were passed to the NATURALJOINUSAGE function. The minimum argument count for the function is 1."),
            1 => dax_err("'NATURALJOINUSAGE' function can only be used as a value filter of SUMMARIZECOLUMNS."),
            _ => dax_err("Too many arguments were passed to the NATURALJOINUSAGE function. The maximum argument count for the function is 1."),
        },
        "EXTERNALMEASURE" if args.len() > 3 => dax_err("Too many arguments were passed to the EXTERNALMEASURE function. The maximum argument count for the function is 3."),
        "EXTERNALMEASURE" => dax_err(EXTERNALMEASURE_UNRESOLVED),
        "ROLLUPISSUBTOTAL" if args.len() >= 2 && !matches!(args[args.len() - 1], Expr::Bracket(_)) => dax_err("Function ROLLUPISSUBTOTAL expects a column reference as argument number 2."),
        _ if args.len() < scalar::min_args(f) => dax_err(&format!("Too few arguments were passed to the {f} function. The minimum argument count for the function is {}.", scalar::min_args(f))),
        _ => Ok(()),
    }
}

/// True when the expression calls EXTERNALMEASURE anywhere (a DEFINE MEASURE is rejected when it is defined).
pub(crate) fn calls_externalmeasure(e: &Expr) -> bool {
    format!("{e:?}").to_uppercase().contains("NAME: \"EXTERNALMEASURE\"")
}

impl Model {
    /// User-defined function `name` (case-insensitive): the query's `DEFINE FUNCTION` bindings first, then the model's own
    /// (`info_meta.USERDEFINEDFUNCTIONS`, the same rows INFO.USERDEFINEDFUNCTIONS reports; notes/44 section A).
    pub(crate) fn udf(&self, name: &str) -> Option<(Vec<dax_parser::Parameter>, Expr)> {
        let key = name.to_lowercase();
        if let Some(u) = self.udfs.borrow().get(&key) {
            return Some(u.clone());
        }
        for r in self.info_meta["USERDEFINEDFUNCTIONS"].as_array()? {
            let Some(n) = r["Name"].as_str() else { continue };
            if !n.eq_ignore_ascii_case(name) {
                continue;
            }
            let src = r["Expression"].as_str()?;
            let parsed = self.parsed(src).ok()?;
            let Expr::Lambda { params, body } = parsed.as_ref() else { return None };
            return Some((params.clone(), (**body).clone()));
        }
        None
    }
}
