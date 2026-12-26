//! Tab-separated CSV with ASCII type tags and hex-encoded UTF-8 strings.
use super::{error, process::io_error};
use crate::value::{Table, Value, R};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::rc::Rc;

const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_ITEMS: usize = 1_000_000;
const SIGNATURE: &str = "Binam-script-1";

struct Writer {
    file: BufWriter<File>,
    remaining: usize,
}

impl Writer {
    fn line<'a>(&mut self, fields: impl IntoIterator<Item = &'a str>) -> R<()> {
        self.put("v")?;
        for field in fields {
            self.put("\t")?;
            self.put(field)?;
        }
        self.put("\n")
    }

    fn put(&mut self, text: &str) -> R<()> {
        self.remaining = self.remaining.checked_sub(text.len()).ok_or_else(limit)?;
        self.file.write_all(text.as_bytes()).map_err(io_error)
    }
}

fn limit() -> crate::value::MError {
    error(
        "El intercambio de scripts supera 50 MiB o un millón de celdas y elementos de estructura.",
    )
}

fn charge(remaining: &mut usize, count: usize) -> R<()> {
    *remaining = remaining.checked_sub(count).ok_or_else(limit)?;
    Ok(())
}

fn encode_text(text: &str) -> R<String> {
    if text.len() > MAX_BYTES / 2 {
        return Err(limit());
    }
    let mut out = String::with_capacity(1 + text.len() * 2);
    out.push('s');
    for byte in text.bytes() {
        write!(out, "{byte:02x}").unwrap();
    }
    Ok(out)
}

fn encode(value: &Value, python_query: bool) -> R<String> {
    Ok(match value.strip() {
        Value::Null => "z".into(),
        Value::Bool(true) => "b1".into(),
        Value::Bool(false) => "b0".into(),
        Value::Num(n) if python_query && n.fract() == 0.0
            && *n >= i64::MIN as f64 && *n < i64::MAX as f64 => format!("i{}", *n as i64),
        Value::Num(n) if n.is_finite() => format!("n{n:e}"),
        Value::Num(_) => "z".into(),
        Value::Text(text) => encode_text(text)?,
        Value::Date(_) if python_query => encode_text("Microsoft.OleDb.Date")?,
        Value::DateTime(ticks) if python_query => {
            let iso = crate::lib_date::iso(value.strip());
            let base = iso.split('.').next().unwrap();
            encode_text(&format!("{base}.{:07}", ticks.rem_euclid(10_000_000)))?
        }
        Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(_, _) | Value::Time(_) => {
            encode_text(&crate::lib_date::iso(value.strip()))?
        }
        Value::Duration(seconds) => encode_text(&crate::lib_date::iso_duration(*seconds))?,
        Value::Err(e) => return Err((**e).clone()),
        _ => return Err(error("Los scripts admiten celdas escalares, no tablas, registros, listas, binarios ni funciones.")),
    })
}

pub(super) fn write_input(
    dir: &Path,
    script: &str,
    inputs: &[(String, Value)],
    python_query: bool,
) -> R<()> {
    let remaining = MAX_BYTES.checked_sub(script.len()).ok_or_else(limit)?;
    std::fs::write(dir.join("user-script.txt"), script).map_err(io_error)?;
    let file = File::create(dir.join("input.tsv")).map_err(io_error)?;
    let mut writer = Writer {
        file: BufWriter::new(file),
        remaining,
    };
    let mut budget = MAX_ITEMS;
    writer.put(SIGNATURE)?;
    writer.put("\n")?;
    for (name, value) in inputs {
        let table = crate::eval::force(value)?.as_table()?;
        charge(&mut budget, 1)?;
        charge(&mut budget, table.cols.len())?;
        let name = encode_text(name)?;
        writer.line([name.as_str(), table.rows.len().to_string().as_str()])?;
        writer.put("v")?;
        for col in &table.cols {
            writer.put("\t")?;
            writer.put(&encode_text(col)?)?;
        }
        writer.put("\n")?;
        for row in &table.rows {
            charge(&mut budget, 1 + table.cols.len())?;
            writer.put("v")?;
            for index in 0..table.cols.len() {
                writer.put("\t")?;
                writer.put(&encode(
                    row.get(index).unwrap_or(&Value::Null),
                    python_query,
                )?)?;
            }
            writer.put("\n")?;
        }
    }
    writer.file.flush().map_err(io_error)
}

fn invalid() -> crate::value::MError {
    error("El intérprete devolvió un intercambio de tablas inválido.")
}

fn decode_text(field: &str) -> R<String> {
    let bytes = field.as_bytes().strip_prefix(b"s").ok_or_else(invalid)?;
    if bytes.len() % 2 != 0 {
        return Err(invalid());
    }
    let read_hex = |byte: u8| {
        (byte as char)
            .to_digit(16)
            .map(|digit| digit as u8)
            .ok_or_else(invalid)
    };
    let decoded = bytes
        .chunks_exact(2)
        .map(|pair| Ok(read_hex(pair[0])? * 16 + read_hex(pair[1])?))
        .collect::<R<Vec<_>>>()?;
    String::from_utf8(decoded).map_err(|_| invalid())
}

fn fields(line: &str) -> R<std::str::Split<'_, char>> {
    let mut fields = line.split('\t');
    if fields.next() != Some("v") {
        return Err(invalid());
    }
    Ok(fields)
}

struct Reader<R> {
    file: R,
    remaining: usize,
    line: String,
}

impl<B: BufRead> Reader<B> {
    fn line(&mut self) -> R<Option<&str>> {
        use std::io::Read;
        self.line.clear();
        let count = self
            .file
            .by_ref()
            .take(self.remaining as u64 + 1)
            .read_line(&mut self.line)
            .map_err(io_error)?;
        charge(&mut self.remaining, count)?;
        if count == 0 {
            return Ok(None);
        }
        self.line.strip_suffix('\n').map(Some).ok_or_else(invalid)
    }
}

pub(super) fn read_small(path: &Path, max: usize) -> R<Option<Vec<u8>>> {
    let file = File::open(path).map_err(io_error)?;
    let length = file.metadata().map_err(io_error)?.len();
    if length > max as u64 {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(max as u64 + 1).read_to_end(&mut bytes).map_err(io_error)?;
    Ok((bytes.len() <= max).then_some(bytes))
}

pub(super) fn read_output(
    dir: &Path,
    buffer_limit: Option<usize>,
) -> R<(Value, Option<Vec<u8>>)> {
    let path = dir.join("output.tsv");
    let meta = std::fs::symlink_metadata(&path).map_err(io_error)?;
    if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
        return Err(limit());
    }
    if let Some(limit) = buffer_limit {
        if let Some(bytes) = read_small(&path, limit)? {
            let value = decode_output(std::io::Cursor::new(&bytes))?;
            return Ok((value, Some(bytes)));
        }
    }
    let value = decode_output(BufReader::new(File::open(path).map_err(io_error)?))?;
    Ok((value, None))
}

pub(super) fn decode_output(file: impl BufRead) -> R<Value> {
    let mut reader = Reader {
        file,
        remaining: MAX_BYTES,
        line: String::new(),
    };
    if reader.line()? != Some(SIGNATURE) {
        return Err(invalid());
    }
    let mut results = Vec::new();
    let mut names = BTreeSet::new();
    let mut budget = MAX_ITEMS;
    while let Some(line) = reader.line()? {
        charge(&mut budget, 1)?;
        let mut header = fields(line)?;
        let name = decode_text(header.next().ok_or_else(invalid)?)?;
        let count: usize = header
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
        if header.next().is_some() || !names.insert(name.clone()) {
            return Err(invalid());
        }
        let mut cols = Vec::new();
        for field in fields(reader.line()?.ok_or_else(invalid)?)? {
            charge(&mut budget, 1)?;
            cols.push(decode_text(field)?);
        }
        charge(
            &mut budget,
            count.checked_mul(1 + cols.len()).ok_or_else(limit)?,
        )?;
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            let mut row = Vec::with_capacity(cols.len());
            for field in fields(reader.line()?.ok_or_else(invalid)?)? {
                if row.len() == cols.len() {
                    return Err(invalid());
                }
                row.push(Value::Text(decode_text(field)?));
            }
            if row.len() != cols.len() {
                return Err(invalid());
            }
            rows.push(row);
        }
        let mut frame = Table::new(unique_columns(cols), rows);
        frame.types = vec![crate::ty::Ty::P("text"); frame.cols.len()];
        results.push((name, frame));
    }
    results.sort_by_cached_key(|(name, _)| name.to_uppercase().encode_utf16().collect::<Vec<_>>());
    let mut table = Table::new(
        vec!["Name".into(), "Value".into()],
        results
            .into_iter()
            .map(|(name, frame)| vec![Value::Text(name), Value::Table(Rc::new(frame))])
            .collect(),
    );
    table.types = vec![
        crate::ty::nullable(crate::ty::Ty::P("text")),
        crate::ty::Ty::P("table"),
    ];
    Ok(Value::Table(Rc::new(table)))
}

fn unique_columns(mut cols: Vec<String>) -> Vec<String> {
    use std::collections::BTreeMap;
    let mut reserved: BTreeSet<_> = cols.iter().cloned().collect();
    let mut next_suffix = BTreeMap::new();
    for col in &mut cols {
        let suffix = next_suffix.entry(col.clone()).or_insert(0);
        if *suffix != 0 {
            loop {
                let candidate = format!("{col}_{suffix}");
                *suffix += 1;
                if reserved.insert(candidate.clone()) {
                    *col = candidate;
                    break;
                }
            }
        } else {
            *suffix = 1;
        }
    }
    cols
}

#[cfg(test)]
mod signature_tests {
    #[test]
    fn los_scripts_usan_la_misma_firma_que_rust() {
        for (name, script) in [("input.R", include_str!("input.R")), ("wrapper.R", include_str!("wrapper.R")), ("input.py", include_str!("input.py"))] {
            assert!(script.contains(&format!("\"{}", super::SIGNATURE)), "{name}");
        }
    }
}
