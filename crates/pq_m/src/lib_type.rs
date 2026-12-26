//! Type values and metadata: Type.*, Value.Type/Is/As/ReplaceType, Value.*Metadata, Table.Schema/Keys/ColumnsOfType, Table.TransformColumnTypes.

use crate::ty::{self, any, Fld, Key, Ty};
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Type.Is", "Type.IsNullable", "Type.NonNullable", "Type.ListItem", "Type.OpenRecord", "Type.ClosedRecord", "Type.IsOpenRecord", "Type.RecordFields", "Type.ForRecord", "Type.ForFunction", "Type.FunctionParameters",
    "Type.FunctionRequiredParameters", "Type.FunctionReturn", "Type.Union", "Type.Facets", "Type.ReplaceFacets", "Type.TableColumn", "Type.TableRow", "Type.TableKeys", "Type.AddTableKey", "Type.ReplaceTableKeys",
    "Type.TablePartitionKey", "Type.ReplaceTablePartitionKey", "Type.TableSchema", "Value.Type", "Value.Is", "Value.As", "Value.ReplaceType", "Value.Metadata", "Value.RemoveMetadata", "Value.ReplaceMetadata",
    "Table.Schema", "Table.Keys", "Table.AddKey", "Table.ReplaceKeys", "Table.PartitionKey", "Table.ReplacePartitionKey", "Table.ColumnsOfType", "Table.TransformColumnTypes",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn tv(t: Ty) -> Value {
    Value::Type(Rc::new(t))
}

fn ty_arg(a: &[Value], i: usize) -> R<Ty> {
    match arg(a, i)? {
        Value::Type(t) => Ok((**t).clone()),
        v => err("Expression.Error", format!("We cannot convert the value {} to type Type.", v.show())),
    }
}

fn field_rec(f: &Fld) -> Value {
    Value::record(vec![("Type".into(), tv(f.ty.clone())), ("Optional".into(), Value::Bool(f.opt))])
}

fn key_rec(k: &Key) -> Value {
    Value::record(vec![("Columns".into(), Value::list(k.cols.iter().cloned().map(Value::text).collect())), ("Primary".into(), Value::Bool(k.primary))])
}

fn keys_of(v: &Value) -> R<Vec<Key>> {
    v.as_list()?
        .iter()
        .map(|k| match k.strip() {
            Value::Record(r) => {
                let g = |n: &str| r.iter().find(|(x, _)| x == n).map(|x| x.1.clone());
                let cols = g("Columns").ok_or_else(|| MError::new("Expression.Error", "The field 'Columns' of the record wasn't found."))?.as_list()?.iter().map(|c| c.as_text().map(str::to_string)).collect::<R<_>>()?;
                Ok(Key { cols, primary: matches!(g("Primary"), Some(Value::Bool(true))) })
            }
            o => err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
        })
        .collect()
}

fn add_key(keys: &[Key], cols: Vec<String>, primary: bool) -> R<Vec<Key>> {
    if primary && keys.iter().any(|k| k.primary) {
        return err("Expression.Error", "A primary key already exists in the given table type.");
    }
    let mut v = keys.to_vec();
    v.push(Key { cols, primary });
    Ok(v)
}

fn name_list(v: &Value) -> R<Vec<String>> {
    match v.strip() {
        Value::Text(t) => Ok(vec![t.clone()]),
        v => v.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect(),
    }
}

fn rec_fields(t: &Ty) -> R<(Vec<Fld>, bool)> {
    match t {
        Ty::Rec { fields, open } => Ok((fields.clone(), *open)),
        Ty::Tab { fields, .. } => Ok((fields.clone(), false)),
        Ty::P("record" | "table") => Ok((vec![], true)),
        Ty::Nullable(x) => rec_fields(x),
        o => err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
    }
}

pub fn schema(t: &Table) -> Value {
    schema_of(&(0..t.cols.len()).map(|i| (t.cols[i].clone(), t.col_ty(i))).collect::<Vec<_>>())
}

fn schema_of(cols: &[(String, Ty)]) -> Value {
    let names = ["Name", "Position", "TypeName", "Kind", "IsNullable", "NumericPrecisionBase", "NumericPrecision", "NumericScale", "IsSigned", "DateTimePrecision", "IsUtc", "MaxLength", "IsVariableLength", "NativeTypeName", "NativeDefaultExpression", "NativeExpression", "Description", "IsWritable", "FieldCaption"];
    let rows = cols
        .iter()
        .enumerate()
        .map(|(i, (n, t))| {
            let mut r = vec![Value::text(n.clone()), Value::Num(i as f64), Value::text(ty::type_name(t)), Value::text(ty::kind(t)), Value::Bool(ty::is_nullable(t))];
            r.extend(std::iter::repeat(Value::Null).take(names.len() - 5));
            r
        })
        .collect();
    Value::Table(Rc::new(Table::new(names.iter().map(|s| s.to_string()).collect(), rows)))
}

fn union(ts: &[Ty]) -> Ty {
    let mut out: Option<Ty> = None;
    for t in ts {
        out = Some(match out {
            None => t.clone(),
            Some(o) if ty::type_is(t, &o) => o,
            Some(o) if ty::type_is(&o, t) => t.clone(),
            Some(o) if ty::non_nullable(&o) == ty::non_nullable(t) => ty::nullable(ty::non_nullable(t)),
            Some(_) => any(),
        });
    }
    out.unwrap_or(Ty::P("none"))
}

/// Convert a value to a column type the way Table.TransformColumnTypes does.
pub fn convert(v: &Value, t: &Ty, culture: Option<&Value>) -> R<Value> {
    let v = v.strip();
    if matches!(v, Value::Null) {
        return Ok(Value::Null);
    }
    let b = ty::non_nullable(t);
    let cul = |mut a: Vec<Value>| -> Vec<Value> {
        if let Some(c) = culture {
            a.push(c.clone());
        }
        a
    };
    let call = |f: &str, a: Vec<Value>| crate::eval::call_builtin(f, &a);
    let Ty::P(k) = b else { return err("Expression.Error", "The specified type was not recognized.") };
    // empty text is null for every type but text (oracle/m/14_inferencia_tipos.txt)
    if matches!(v, Value::Text(s) if s.is_empty()) && !matches!(k, "text" | "any" | "anynonnull") {
        return Ok(Value::Null);
    }
    Ok(match k {
        "any" | "anynonnull" => v.clone(),
        "text" => match v {
            Value::Text(_) => v.clone(),
            _ => call("Text.From", cul(vec![v.clone()]))?,
        },
        "logical" => call("Logical.From", vec![v.clone()])?,
        "date" => call("Date.From", cul(vec![v.clone()]))?,
        "datetime" => call("DateTime.From", cul(vec![v.clone()]))?,
        "datetimezone" => call("DateTimeZone.From", cul(vec![v.clone()]))?,
        "time" => call("Time.From", cul(vec![v.clone()]))?,
        "duration" => call("Duration.From", cul(vec![v.clone()]))?,
        "binary" => call("Binary.From", vec![v.clone()])?,
        "number" | "Double" | "Decimal" | "Int8" | "Int16" | "Int32" | "Int64" | "Byte" | "Single" | "Currency" | "Percentage" => {
            let n = match v {
                Value::Num(_) => v.clone(),
                Value::Text(s) => {
                    let c = crate::culture::arg(culture.and_then(|c| c.as_text().ok()));
                    match crate::culture::parse_number_ext(s, c) {
                        Some(x) => Value::Num(x.v),
                        None => call("Number.From", cul(vec![v.clone()]))?,
                    }
                }
                _ => call("Number.From", cul(vec![v.clone()]))?,
            };
            let x = n.as_num()?;
            match k {
                "Int8" | "Int16" | "Int32" | "Int64" | "Byte" => {
                    let r = call(&format!("{k}.From"), vec![n])?;
                    let (lo, hi) = match k {
                        "Int8" => (-128.0, 127.0),
                        "Int16" => (-32768.0, 32767.0),
                        "Int32" => (-2147483648.0, 2147483647.0),
                        "Byte" => (0.0, 255.0),
                        _ => (-9.3e18, 9.3e18),
                    };
                    let y = r.as_num()?;
                    if y < lo || y > hi {
                        return err("Expression.Error", format!("The number is outside the range of a {k} value."));
                    }
                    r
                }
                "Currency" => call("Currency.From", vec![Value::Num(x)])?,
                "Single" => Value::Num(x as f32 as f64),
                _ => n,
            }
        }
        _ => return err("Expression.Error", "The specified type was not recognized."),
    })
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Type.Is" => Ok(Value::Bool(ty::type_is(&ty_arg(a, 0)?, &ty_arg(a, 1)?))),
        "Type.IsNullable" => Ok(Value::Bool(ty::is_nullable(&ty_arg(a, 0)?))),
        "Type.NonNullable" => Ok(tv(ty::non_nullable(&ty_arg(a, 0)?))),
        "Type.ListItem" => Ok(tv(match ty_arg(a, 0)? {
            Ty::ListOf(x) => (*x).clone(),
            Ty::P("list") => any(),
            o => return err("Expression.Error", format!("We cannot convert the value {} to type List.", o.show())),
        })),
        "Type.OpenRecord" | "Type.ClosedRecord" => {
            let (fields, _) = rec_fields(&ty_arg(a, 0)?)?;
            Ok(tv(Ty::Rec { fields, open: name == "Type.OpenRecord" }))
        }
        "Type.IsOpenRecord" => Ok(Value::Bool(rec_fields(&ty_arg(a, 0)?)?.1)),
        "Type.RecordFields" => Ok(Value::record(rec_fields(&ty_arg(a, 0)?)?.0.iter().map(|f| (f.name.clone(), field_rec(f))).collect())),
        "Type.ForRecord" => {
            let Value::Record(r) = arg(a, 0)? else { return err("Expression.Error", "We cannot convert the value to type Record.") };
            let mut fields = vec![];
            for (n, f) in r.iter() {
                let Value::Record(fr) = f.strip() else { return err("Expression.Error", "We cannot convert the value to type Record.") };
                let g = |k: &str| fr.iter().find(|(x, _)| x == k).map(|x| x.1.clone());
                let ty = match g("Type") {
                    Some(Value::Type(t)) => (*t).clone(),
                    _ => return err("Expression.Error", "The field 'Type' of the record wasn't found."),
                };
                fields.push(Fld { name: n.clone(), ty, opt: matches!(g("Optional"), Some(Value::Bool(true))) });
            }
            Ok(tv(Ty::Rec { fields, open: matches!(arg(a, 1)?, Value::Bool(true)) }))
        }
        "Type.ForFunction" => {
            let Value::Record(sig) = arg(a, 0)? else { return err("Expression.Error", "We cannot convert the value to type Record.") };
            let ret = match sig.iter().find(|(k, _)| k == "ReturnType").map(|x| x.1.strip().clone()) {
                Some(Value::Type(t)) => (*t).clone(),
                _ => any(),
            };
            let min = arg(a, 1)?.as_num()? as usize;
            let params = match sig.iter().find(|(k, _)| k == "Parameters").map(|x| x.1.strip().clone()) {
                Some(Value::Record(ps)) => ps
                    .iter()
                    .enumerate()
                    .map(|(i, (n, t))| match t.strip() {
                        Value::Type(t) => Ok(Fld { name: n.clone(), ty: (**t).clone(), opt: i >= min }),
                        o => err("Expression.Error", format!("We cannot convert the value {} to type Type.", o.show())),
                    })
                    .collect::<R<_>>()?,
                _ => vec![],
            };
            Ok(tv(Ty::Fun { params, ret: Rc::new(ret) }))
        }
        "Type.FunctionParameters" | "Type.FunctionRequiredParameters" | "Type.FunctionReturn" => match ty_arg(a, 0)? {
            Ty::Fun { params, ret } => Ok(match name {
                "Type.FunctionParameters" => Value::record(params.iter().map(|p| (p.name.clone(), tv(p.ty.clone()))).collect()),
                "Type.FunctionRequiredParameters" => Value::Num(params.iter().filter(|p| !p.opt).count() as f64),
                _ => tv((*ret).clone()),
            }),
            Ty::P("function") => Ok(match name {
                "Type.FunctionParameters" => Value::record(vec![]),
                "Type.FunctionRequiredParameters" => Value::Num(0.0),
                _ => tv(any()),
            }),
            o => err("Expression.Error", format!("We cannot convert the value {} to type Function.", o.show())),
        },
        "Type.Union" => Ok(tv(union(&arg(a, 0)?.as_list()?.iter().map(|t| match t.strip() {
            Value::Type(t) => Ok((**t).clone()),
            o => err("Expression.Error", format!("We cannot convert the value {} to type Type.", o.show())),
        }).collect::<R<Vec<_>>>()?))),
        "Type.Facets" => Ok(Value::record(["NumericPrecisionBase", "NumericPrecision", "NumericScale", "IsSigned", "DateTimePrecision", "IsUtc", "MaxLength", "IsVariableLength", "NativeTypeName", "NativeDefaultExpression", "NativeExpression"].iter().map(|k| (k.to_string(), Value::Null)).collect())),
        "Type.ReplaceFacets" => Ok(tv(ty_arg(a, 0)?)),
        "Type.TableColumn" => {
            let t = ty_arg(a, 0)?;
            let n = arg(a, 1)?.as_text()?;
            match ty::tab_fields(&t) {
                Some((f, _)) => f.iter().find(|x| x.name == n).map(|x| tv(x.ty.clone())).ok_or_else(|| MError::new("Expression.Error", format!("The column '{n}' of the table wasn't found."))),
                None => err("Expression.Error", format!("The column '{n}' of the table wasn't found.")),
            }
        }
        "Type.TableRow" => Ok(tv(match ty_arg(a, 0)? {
            Ty::Tab { fields, .. } => Ty::Rec { fields, open: false },
            Ty::P("table") => Ty::P("record"),
            o => return err("Expression.Error", format!("We cannot convert the value {} to type Table.", o.show())),
        })),
        "Type.TableKeys" => Ok(Value::list(ty::tab_fields(&ty_arg(a, 0)?).map(|x| x.1.iter().map(key_rec).collect()).unwrap_or_default())),
        "Type.AddTableKey" | "Type.ReplaceTableKeys" => {
            let t = ty_arg(a, 0)?;
            let Ty::Tab { fields, keys } = t else { return err("Expression.Error", "We cannot convert the value to type Table.") };
            let keys = if name == "Type.AddTableKey" {
                let cols = name_list(arg(a, 1)?)?;
                if let Some(c) = cols.iter().find(|c| !fields.iter().any(|f| &f.name == *c)) {
                    return err("Expression.Error", format!("The column '{c}' of the table wasn't found."));
                }
                add_key(&keys, cols, matches!(arg(a, 2)?, Value::Bool(true)))?
            } else {
                keys_of(arg(a, 1)?)?
            };
            Ok(tv(Ty::Tab { fields, keys }))
        }
        "Type.TablePartitionKey" => Ok(Value::Null),
        "Type.ReplaceTablePartitionKey" => Ok(tv(ty_arg(a, 0)?)),
        "Type.TableSchema" => Ok(match ty_arg(a, 0)? {
            Ty::Tab { fields, .. } => schema_of(&fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect::<Vec<_>>()),
            _ => schema_of(&[]),
        }),
        "Value.Type" => Ok(tv(ty::of_value(arg(a, 0)?))),
        "Value.Is" => Ok(Value::Bool(ty::value_is(arg(a, 0)?, &ty_arg(a, 1)?))),
        "Value.As" => {
            let (v, t) = (arg(a, 0)?, ty_arg(a, 1)?);
            if ty::value_is(v, &t) { Ok(a[0].clone()) } else { err("Expression.Error", format!("We cannot convert the value {} to type {}.", v.show(), t.show())) }
        }
        "Value.ReplaceType" => {
            let (v, t) = (arg(a, 0)?, ty_arg(a, 1)?);
            if !ty::value_is(v, &t) {
                return err("Expression.Error", format!("We cannot convert the value {} to type {}.", v.show(), t.show()));
            }
            match (v, ty::tab_fields(&t)) {
                (Value::Table(tb), Some((f, k))) => {
                    if f.len() != tb.cols.len() {
                        return err("Expression.Error", "The specified value cannot be converted to the specified type.");
                    }
                    let mut n = (**tb).clone();
                    n.cols = f.iter().map(|x| x.name.clone()).collect();
                    n.types = f.iter().map(|x| x.ty.clone()).collect();
                    n.keys = k.to_vec();
                    Ok(Value::Table(Rc::new(n)))
                }
                _ => Ok(a[0].clone()),
            }
        }
        "Value.Metadata" => Ok(match &a[0] {
            Value::Meta(_, m) => Value::Record(m.clone()),
            _ => Value::record(vec![]),
        }),
        "Value.RemoveMetadata" => {
            let v = a[0].strip().clone();
            match a.get(1).map(|x| x.strip()) {
                None | Some(Value::Null) => Ok(v),
                Some(names) => {
                    let names = names.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<Vec<_>>>()?;
                    match &a[0] {
                        Value::Meta(_, m) => {
                            let rest: Vec<(String, Value)> = m.iter().filter(|(k, _)| !names.contains(k)).cloned().collect();
                            Ok(Value::Meta(Rc::new(v), Rc::new(rest)))
                        }
                        _ => Ok(v),
                    }
                }
            }
        }
        "Value.ReplaceMetadata" => {
            let v = a[0].strip().clone();
            match arg(a, 1)? {
                Value::Record(r) => Ok(Value::Meta(Rc::new(v), r.clone())),
                Value::Null => Ok(v),
                o => err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
            }
        }
        "Table.Schema" => Ok(schema(arg(a, 0)?.as_table()?.as_ref())),
        "Table.Keys" => Ok(Value::list(arg(a, 0)?.as_table()?.keys.iter().map(key_rec).collect())),
        "Table.PartitionKey" => {
            arg(a, 0)?.as_table()?;
            Ok(Value::Null)
        }
        "Table.ReplacePartitionKey" => Ok(a[0].clone()),
        "Table.AddKey" | "Table.ReplaceKeys" => {
            let t = arg(a, 0)?.as_table()?;
            let mut n = (*t).clone();
            if name == "Table.AddKey" {
                let cols = name_list(arg(a, 1)?)?;
                if let Some(c) = cols.iter().find(|c| !t.cols.contains(c)) {
                    return err("Expression.Error", format!("The column '{c}' of the table wasn't found."));
                }
                n.keys = add_key(&t.keys, cols, matches!(arg(a, 2)?, Value::Bool(true)))?;
            } else {
                n.keys = keys_of(arg(a, 1)?)?;
            }
            Ok(Value::Table(Rc::new(n)))
        }
        "Table.ColumnsOfType" => {
            let t = arg(a, 0)?.as_table()?;
            let wanted: Vec<Ty> = arg(a, 1)?.as_list()?.iter().map(|x| match x.strip() {
                Value::Type(t) => Ok((**t).clone()),
                o => err("Expression.Error", format!("We cannot convert the value {} to type Type.", o.show())),
            }).collect::<R<_>>()?;
            Ok(Value::list((0..t.cols.len()).filter(|&i| wanted.iter().any(|w| ty::type_is(&t.col_ty(i), w))).map(|i| Value::text(t.cols[i].clone())).collect()))
        }
        "Table.TransformColumnTypes" => {
            let t = arg(a, 0)?.as_table()?;
            let specs = arg(a, 1)?.as_list()?;
            let specs: Vec<Vec<Value>> = if matches!(specs.first().map(|x| x.strip()), Some(Value::List(_))) { specs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![specs.to_vec()] };
            let opts = a.get(2).map(|c| c.strip()).filter(|c| !matches!(c, Value::Null));
            let culture_v = match opts {
                Some(Value::Record(_)) => crate::lib_extra::opt_field_pub(opts, "Culture").cloned(),
                o => o.cloned(),
            };
            let culture = culture_v.as_ref().filter(|c| !matches!(c, Value::Null));
            // MissingField.Error = 0, Ignore = 1, UseNull = 2
            let missing = match crate::lib_extra::opt_field_pub(opts, "MissingField") {
                Some(Value::Num(m)) => *m as i32,
                _ => 0,
            };
            let mut n = (*t).clone();
            if n.types.is_empty() {
                n.types = vec![any(); n.cols.len()];
            }
            for s in &specs {
                let (cn, ct) = (s.first().ok_or_else(|| MError::new("Expression.Error", "Invalid column specification."))?.as_text()?, match s.get(1).map(|x| x.strip()) {
                    Some(Value::Type(t)) => (**t).clone(),
                    _ => return err("Expression.Error", "The specified type was not recognized."),
                });
                let i = match (t.cols.iter().position(|c| c == cn), missing) {
                    (Some(i), _) => i,
                    (None, 1) => continue,
                    (None, 2) => {
                        n.cols.push(cn.to_string());
                        n.types.push(any());
                        for r in n.rows.iter_mut() {
                            r.push(Value::Null);
                        }
                        n.cols.len() - 1
                    }
                    _ => return err("Expression.Error", format!("The column '{cn}' of the table wasn't found.")),
                };
                if !matches!(ty::non_nullable(&ct), Ty::P(_)) {
                    return err("Expression.Error", "The specified type was not recognized.");
                }
                for r in n.rows.iter_mut() {
                    r[i] = match convert(&r[i], &ct, culture) {
                        Ok(v) => v,
                        Err(e) => Value::Err(Rc::new(e)),
                    };
                }
                n.types[i] = if matches!(ty::non_nullable(&ct), Ty::P("any" | "anynonnull")) { ct } else { ty::nullable(ty::non_nullable(&ct)) };
            }
            Ok(Value::Table(Rc::new(n)))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}
