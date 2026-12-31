//! Visuales cuyas medidas son sumas sencillas: una sola pasada por la tabla llena todos los grupos, en vez de
//! filtrarla una vez por combinación. Lo que no se puede asegurar que dé lo mismo devuelve `None` y sigue el camino
//! de siempre; también cualquier error al calcular, para que el mensaje sea el de siempre.

use super::*;
use crate::context::{Dict, RelIndex};
use crate::tables::{number, Agg, Batch};
use std::cell::Cell;
use std::sync::Arc;

/// Valores que el atajo acumula a la vez (combinaciones × medidas): unos 170 MB. Por encima, el camino de siempre,
/// que descarta las combinaciones en blanco según las calcula.
const MAX_SCAN_VALUES: usize = 1_000_000;

thread_local! {
    static OFF: Cell<bool> = const { Cell::new(false) };
    static USED: Cell<u64> = const { Cell::new(0) };
}

/// Para las pruebas: apaga el atajo y deja comparar con el cálculo por combinaciones.
#[doc(hidden)]
pub fn set_group_scan(on: bool) {
    OFF.set(!on);
}

/// Para las pruebas: cuántas consultas resolvió el atajo en este hilo.
#[doc(hidden)]
pub fn group_scans() -> u64 {
    USED.get()
}

enum Source<'a> {
    /// `SUM(T[c])`
    Column(&'a [Value]),
    /// `SUMX(T, …)` hecho solo de columnas y operaciones
    Rows(Batch<'a>),
    /// `COUNTROWS(T)`
    Count,
}

fn even(t: &Table) -> bool {
    t.cols.iter().all(|c| c.1.len() == t.rows())
}

/// Del número de una combinación a su fila de resultado: en un arreglo si caben todos, si no en un mapa.
enum Slots {
    Direct(Vec<u32>),
    Map(HashMap<u64, u32>),
}

impl Slots {
    fn new(size: u64, combos: usize) -> Self {
        if size <= 1 << 20 { Slots::Direct(vec![u32::MAX; size as usize]) } else { Slots::Map(HashMap::with_capacity(combos)) }
    }

    /// `false` si ese número ya tenía fila.
    fn insert(&mut self, at: u64, slot: usize) -> bool {
        match self {
            Slots::Direct(v) => std::mem::replace(&mut v[at as usize], slot as u32) == u32::MAX,
            Slots::Map(m) => m.insert(at, slot as u32).is_none(),
        }
    }

    #[inline]
    fn get(&self, at: u64) -> Option<usize> {
        let slot = match self {
            Slots::Direct(v) => v[at as usize],
            Slots::Map(m) => *m.get(&at)?,
        };
        (slot != u32::MAX).then_some(slot as usize)
    }
}

struct Measure<'a> {
    table: &'a Table,
    source: Source<'a>,
}

/// De qué grupo es cada fila de la tabla, para una de las columnas agrupadas.
enum Code {
    Own(Arc<Dict>),
    Related(Arc<RelIndex>, Arc<Dict>),
}

impl Code {
    fn dict(&self) -> &Dict {
        match self {
            Code::Own(d) | Code::Related(_, d) => d,
        }
    }

    /// El código de las filas en blanco: el del blanco de la columna o uno propio si no tiene.
    fn blank(&self) -> u32 {
        let d = self.dict();
        d.map.get(&Key::Blank).copied().unwrap_or(d.keys.len() as u32)
    }

    fn of(&self, row: usize, blank: u32) -> u32 {
        match self {
            Code::Own(d) => d.codes[row],
            Code::Related(ix, d) => ix.one_row(row).map_or(blank, |one| d.codes[one]),
        }
    }
}

impl Model {
    /// Los valores de las medidas para cada combinación, o `None` si la consulta no es de las que cubre el atajo.
    pub(crate) fn group_scan(&self, groups: &[(String, String)], measures: &[(&Expr, &str)], combos: &[Vec<Value>], ctx: &Ctx) -> R<Option<Vec<Vec<Value>>>> {
        if OFF.get() || measures.is_empty() || combos.is_empty() || !self.calc_groups.is_empty() || combos.len().saturating_mul(measures.len()) > MAX_SCAN_VALUES {
            return Ok(None);
        }
        // las conversiones de texto a número usan la cultura del modelo, no la que dejara el hilo
        crate::scalar::set_loc(self.loc());
        let Some(measures) = measures.iter().map(|(e, home)| self.scannable(e, ctx, home, 0)).collect::<Option<Vec<_>>>() else { return Ok(None) };
        let mut out = vec![vec![Value::Blank; measures.len()]; combos.len()];
        let mut done = vec![false; measures.len()];
        for first in 0..measures.len() {
            if done[first] {
                continue;
            }
            // las medidas sobre la misma tabla comparten la pasada
            let table = measures[first].table;
            // con columnas de distinto largo (un proyecto mal formado) no se puede indexar por fila
            if !even(table) || !groups.iter().all(|(t, _)| self.table(t).is_ok_and(even)) {
                return Ok(None);
            }
            let same: Vec<usize> = (first..measures.len()).filter(|&m| std::ptr::eq(measures[m].table, table)).collect();
            same.iter().for_each(|&m| done[m] = true);
            let Some(codes) = groups.iter().map(|(t, c)| self.group_code(table, t, c)).collect::<Option<Vec<_>>>() else { return Ok(None) };

            // cada combinación es un número de base mixta con los códigos de sus valores
            let mut weights = Vec::with_capacity(codes.len());
            let mut size = 1u64;
            for code in &codes {
                weights.push(size);
                let Some(next) = size.checked_mul(code.dict().keys.len() as u64 + 1) else { return Ok(None) };
                size = next;
            }
            let mut slots = Slots::new(size, combos.len());
            'combos: for (slot, combo) in combos.iter().enumerate() {
                let mut at = 0;
                for ((code, weight), value) in codes.iter().zip(&weights).zip(combo) {
                    let key = value.key();
                    let found = match code.dict().map.get(&key) {
                        Some(&c) => c,
                        None if key == Key::Blank => code.blank(),
                        // ninguna fila tiene ese valor: la combinación queda en blanco
                        None => continue 'combos,
                    };
                    at += u64::from(found) * weight;
                }
                if !slots.insert(at, slot) {
                    return Ok(None);
                }
            }

            // una sola lista para todas las combinaciones: (acumulado, filas) de cada medida, seguidas
            let mut totals: Vec<(Agg, usize)> = std::iter::repeat_with(|| (Agg::for_function("SUM"), 0)).take(combos.len() * same.len()).collect();
            let blanks: Vec<u32> = codes.iter().map(Code::blank).collect();
            let visible = self.rows_in(&table.name, ctx)?;
            let count = visible.as_ref().map_or(table.rows(), |rows| rows.len());
            for n in 0..count {
                if n % 1024 == 0 {
                    eval_checkpoint()?;
                }
                let row = visible.as_ref().map_or(n, |rows| rows[n] as usize);
                let at = codes.iter().zip(&weights).zip(&blanks).map(|((code, weight), &blank)| u64::from(code.of(row, blank)) * weight).sum::<u64>();
                let Some(slot) = slots.get(at) else { continue };
                for (&m, total) in same.iter().zip(&mut totals[slot * same.len()..]) {
                    match &measures[m].source {
                        Source::Column(values) => match number(&values[row]) {
                            Some(x) => total.0.add_number(x),
                            None => total.0.add(self, &values[row]),
                        },
                        Source::Rows(batch) => match Model::batch_number(batch, row) {
                            Some(x) => total.0.add_number(x),
                            None => match self.batch_value(batch, row) {
                                Ok(value) => total.0.add(self, &value),
                                Err(_) => return Ok(None),
                            },
                        },
                        Source::Count => total.1 += 1,
                    }
                }
            }
            let mut totals = totals.into_iter();
            for slot in 0..combos.len() {
                if slot % 1024 == 0 {
                    eval_checkpoint()?;
                }
                for (&m, (sum, rows)) in same.iter().zip(totals.by_ref()) {
                    let value = match measures[m].source {
                        Source::Count if rows == 0 => Value::Blank,
                        Source::Count => Value::Num(rows as f64),
                        _ => match sum.finish("SUM") {
                            Ok(value) => value,
                            Err(_) => return Ok(None),
                        },
                    };
                    out[slot][m] = numeric_mode(value, self.float_only);
                }
            }
        }
        USED.set(USED.get() + 1);
        Ok(Some(out))
    }

    fn scannable<'a>(&'a self, e: &Expr, ctx: &Ctx, home: &str, depth: u8) -> Option<Measure<'a>> {
        match e {
            Expr::Bracket(name) if depth < 8 => {
                let (home, source) = self.measures.get(&name.to_lowercase())?;
                let parsed = self.parsed(source).ok()?;
                self.scannable(&parsed, ctx, home, depth + 1)
            }
            Expr::Call { name, args } => match (name.to_uppercase().as_str(), args.as_slice()) {
                ("SUM", [Expr::Column { table, col, level: None }]) => {
                    let table = self.table(table).ok()?;
                    Some(Measure { table, source: Source::Column(table.col(col)?) })
                }
                ("COUNTROWS", [Expr::Ident(name)]) => Some(Measure { table: self.table(name).ok()?, source: Source::Count }),
                ("SUMX", [Expr::Ident(name), row]) => {
                    let table = self.table(name).ok()?;
                    let batch = self.batch(row, &table.name, ctx, home, &HashMap::new())?;
                    Some(Measure { table, source: Source::Rows(batch) })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Una columna agrupada vale si es de la propia tabla o de una dimensión con una relación directa de clave única.
    fn group_code(&self, fact: &Table, table: &str, col: &str) -> Option<Code> {
        if self.rels.iter().any(|r| r.both) {
            return None;
        }
        let group = self.table(table).ok()?;
        let values = group.col(col)?;
        let dict = self.dict(&group.name.to_lowercase(), &col.to_lowercase(), values);
        if std::ptr::eq(group, fact) {
            return Some(Code::Own(dict));
        }
        let mut incoming = self.rels.iter().enumerate().filter(|(_, r)| r.active && r.to.0.eq_ignore_ascii_case(&group.name));
        let (i, rel) = incoming.next()?;
        if incoming.next().is_some() || !rel.from.0.eq_ignore_ascii_case(&fact.name) || self.rels.iter().any(|r| r.active && r.from.0.eq_ignore_ascii_case(&group.name)) {
            return None;
        }
        let keys = group.col(&rel.to.1)?;
        if keys.iter().map(|v| self.join_key(v.key(), true)).collect::<HashSet<_>>().len() != keys.len() {
            return None;
        }
        Some(Code::Related(self.rel_index(i).ok()?, dict))
    }
}
