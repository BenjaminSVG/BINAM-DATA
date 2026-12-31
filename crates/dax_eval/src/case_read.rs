//! Leer un proyecto sin montar un objeto JSON por celda: las celdas pasan directas a las columnas del modelo.
//!
//! El resultado es el documento de siempre, salvo que cada `tables.*.columns[*].values` que era una lista queda como el número
//! de la columna ya leída (y como nulo si no era una lista, que para `from_case` es lo mismo que vacía).

use super::*;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

/// Las columnas leídas, a la espera de que el modelo las recoja.
#[derive(Default)]
pub struct CaseCells(std::cell::RefCell<Vec<Vec<Value>>>);

/// El documento y sus celdas aparte. Los errores son los de `serde_json`, con su mismo límite de anidamiento.
pub fn read_case(body: &[u8]) -> serde_json::Result<(Json, CaseCells)> {
    let mut columns = Vec::new();
    let mut de = serde_json::Deserializer::from_slice(body);
    let document = Read { at: At::Root, columns: &mut columns }.deserialize(&mut de)?;
    de.end()?;
    Ok((document, CaseCells(columns.into())))
}

impl Model {
    /// `from_case` de un documento de `read_case`. Cada columna se entrega una vez.
    pub fn from_case_read(document: &Json, cells: CaseCells) -> Option<Self> {
        Self::from_case_columns(document, false, |values| {
            let mut column = values.as_u64().and_then(|i| cells.0.borrow_mut().get_mut(i as usize).map(std::mem::take)).unwrap_or_default();
            share_text(&mut column);
            column
        })
    }
}

#[derive(Clone, Copy)]
enum At {
    Root,
    Tables,
    Table,
    Columns,
    Column,
    Values,
}

struct Read<'a> {
    at: At,
    columns: &'a mut Vec<Vec<Value>>,
}

impl<'de> DeserializeSeed<'de> for Read<'_> {
    type Value = Json;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Json, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Read<'_> {
    type Value = Json;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("any valid JSON value")
    }

    // lo que no es objeto ni lista se queda como está; en `values` no puede confundirse con un número de columna
    fn visit_bool<E>(self, v: bool) -> Result<Json, E> {
        Ok(self.plain(Json::Bool(v)))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Json, E> {
        Ok(self.plain(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Json, E> {
        Ok(self.plain(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Json, E> {
        Ok(self.plain(serde_json::Number::from_f64(v).map_or(Json::Null, Json::Number)))
    }
    fn visit_str<E>(self, v: &str) -> Result<Json, E> {
        Ok(self.plain(v.into()))
    }
    fn visit_string<E>(self, v: String) -> Result<Json, E> {
        Ok(self.plain(v.into()))
    }
    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        if let At::Values = self.at {
            let mut column = Vec::new();
            while let Some(value) = seq.next_element::<Json>()? {
                column.push(cell(&value));
            }
            self.columns.push(column);
            return Ok((self.columns.len() - 1).into());
        }
        let at = if let At::Columns = self.at { At::Column } else { At::Root };
        let mut items = Vec::new();
        if let At::Column = at {
            while let Some(item) = seq.next_element_seed(Read { at, columns: &mut *self.columns })? {
                items.push(item);
            }
        } else {
            while let Some(item) = seq.next_element::<Json>()? {
                items.push(item);
            }
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut object = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let at = match self.at {
                At::Root if key == "tables" => Some(At::Tables),
                At::Tables => Some(At::Table),
                At::Table if key == "columns" => Some(At::Columns),
                At::Column if key == "values" => Some(At::Values),
                _ => None,
            };
            let value = match at {
                Some(at) => map.next_value_seed(Read { at, columns: &mut *self.columns })?,
                None => map.next_value::<Json>()?,
            };
            // una clave repetida sustituye a la anterior: sus columnas se sueltan ya, o un archivo hostil acumularía gigabytes
            if let (Some(old), Some(at)) = (object.insert(key, value), at) {
                release(&old, at, self.columns);
            }
        }
        // un objeto donde se esperaban celdas tampoco es una lista
        Ok(if let At::Values = self.at { Json::Null } else { Json::Object(object) })
    }
}

/// Vacía las columnas a las que apuntaba un trozo del documento que ya no se usa.
fn release(old: &Json, at: At, columns: &mut [Vec<Value>]) {
    match at {
        At::Tables => old.as_object().into_iter().flatten().for_each(|(_, table)| release(table, At::Table, columns)),
        At::Table => release(&old["columns"], At::Columns, columns),
        At::Columns => old.as_array().into_iter().flatten().for_each(|column| release(column, At::Column, columns)),
        At::Column => release(&old["values"], At::Values, columns),
        At::Values => {
            if let Some(column) = old.as_u64().and_then(|i| columns.get_mut(i as usize)) {
                *column = Vec::new();
            }
        }
        At::Root => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn replaced_columns_are_dropped_at_once() {
        let column = r#"{"columns":[{"name":"a","values":[1,2,3],"values":[4,5]}]}"#;
        let text = format!(r#"{{"tables":{{"T":{column},"T":{column}}},"tables":{{"U":{column}}},"tables":{{"V":{column}}}}}"#);
        let (_, cells) = super::read_case(text.as_bytes()).unwrap();
        assert_eq!(cells.0.borrow().iter().map(Vec::len).sum::<usize>(), 2);
    }
}

impl Read<'_> {
    fn plain(&self, value: Json) -> Json {
        if let At::Values = self.at {
            Json::Null
        } else {
            value
        }
    }
}
