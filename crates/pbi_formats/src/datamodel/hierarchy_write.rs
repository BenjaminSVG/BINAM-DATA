//! Almacenamiento U$ de las jerarquias (arbol de miembros por niveles): estructura medida en los ABF de Desktop 2.160
//! (d3b_cincuenta: DateTableTemplate y LocalDateTable; old-*: jerarquías de usuario).
//!
//! La tabla de sistema `U$<tabla> (id)$<jerarquia> (id)` tiene 4 columnas de 32 bits sin comprimir y una fila por nodo, ordenados por nivel
//! (todos los nodos del nivel 0, luego los del nivel 1, ...) y, dentro de un nivel, por padre y por el orden del miembro:
//! - `MULTI_LEVEL_ID`: id de dato del miembro en el diccionario de la columna del nivel (2 = vacio);
//! - `PARENT_POS`: posicion (base 1) del nodo padre; 0 en el nivel raiz;
//! - `FIRST_CHILD_POS`: posicion (base 1) del primer hijo; 0 en las hojas;
//! - `CHILD_COUNT`: numero de hijos + 1; 0 en las hojas.
//! `HierarchyStorage.LevelDefinition` lleva, por nivel, `nombre (id de columna)$indice del primer nodo del nivel$`, y
//! `StructureType` vale 1 si ningun id se repite bajo padres distintos en ningun nivel (jerarquia natural) y 2 si alguno se repite.

use super::Value;
use std::cmp::Ordering;
use std::collections::HashMap;

/// Un nivel: ids de dato por fila y valores por los que se ordenan los miembros (la columna de ordenacion o la propia columna).
pub struct Level<'a> {
    pub ids: &'a [u32],
    pub order: &'a [Value],
}

#[derive(Debug, Default, PartialEq)]
pub struct Tree {
    pub mid: Vec<u32>,
    pub par: Vec<u32>,
    pub fcp: Vec<u32>,
    pub cc: Vec<u32>,
    /// Indice del primer nodo de cada nivel.
    pub starts: Vec<usize>,
    /// Ningun id se repite bajo padres distintos (StructureType 1).
    pub natural: bool,
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) | Value::Currency(i) => Some(*i as f64),
        Value::Float(f) | Value::Date(f) => Some(*f),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

fn cmp_value(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Str(x), Value::Str(y)) => x
            .to_lowercase()
            .cmp(&y.to_lowercase())
            .then_with(|| x.cmp(y)),
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            _ => Ordering::Equal,
        },
    }
}

struct Node {
    parent: usize,
    id: u32,
    row: usize,
}

/// Arbol de la jerarquia a partir de las filas de la tabla. `None` si no hay filas o niveles.
pub fn build_tree(levels: &[Level], rows: usize) -> Option<Tree> {
    if rows == 0
        || levels.is_empty()
        || levels
            .iter()
            .any(|l| l.ids.len() != rows || l.order.len() != rows)
    {
        return None;
    }
    let mut parent_of_row: Vec<usize> = vec![0; rows];
    let mut per_level: Vec<Vec<Node>> = Vec::new();
    let mut natural = true;
    for (k, lv) in levels.iter().enumerate() {
        let mut map: HashMap<(usize, u32), usize> = HashMap::new();
        let mut nodes: Vec<Node> = Vec::new();
        let mut row_node: Vec<usize> = vec![0; rows];
        for r in 0..rows {
            let key = (if k == 0 { 0 } else { parent_of_row[r] }, lv.ids[r]);
            let idx = *map.entry(key).or_insert_with(|| {
                nodes.push(Node {
                    parent: key.0,
                    id: key.1,
                    row: r,
                });
                nodes.len() - 1
            });
            row_node[r] = idx;
        }
        let distinct: std::collections::HashSet<u32> = nodes.iter().map(|n| n.id).collect();
        if distinct.len() != nodes.len() {
            natural = false;
        }
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&nodes[a], &nodes[b]);
            x.parent
                .cmp(&y.parent)
                .then_with(|| cmp_value(&lv.order[x.row], &lv.order[y.row]))
                .then_with(|| x.id.cmp(&y.id))
        });
        let mut pos = vec![0usize; nodes.len()];
        for (new, &old) in order.iter().enumerate() {
            pos[old] = new;
        }
        for r in 0..rows {
            parent_of_row[r] = pos[row_node[r]];
        }
        let sorted: Vec<Node> = order
            .iter()
            .map(|&o| Node {
                parent: nodes[o].parent,
                id: nodes[o].id,
                row: nodes[o].row,
            })
            .collect();
        per_level.push(sorted);
    }
    let mut starts = Vec::with_capacity(per_level.len());
    let mut total = 0usize;
    for l in &per_level {
        starts.push(total);
        total += l.len();
    }
    let mut t = Tree {
        natural,
        starts: starts.clone(),
        ..Default::default()
    };
    t.mid.reserve(total);
    for (k, level) in per_level.iter().enumerate() {
        for node in level {
            t.mid.push(node.id);
            t.par.push(if k == 0 {
                0
            } else {
                (starts[k - 1] + node.parent + 1) as u32
            });
        }
    }
    for (k, level) in per_level.iter().enumerate() {
        let last = k + 1 == per_level.len();
        let mut first_child: Vec<Option<(usize, usize)>> = vec![None; level.len()];
        if !last {
            for (j, child) in per_level[k + 1].iter().enumerate() {
                let e = first_child[child.parent].get_or_insert((j, 0));
                e.1 += 1;
            }
        }
        for slot in first_child {
            match slot {
                Some((j, n)) if !last => {
                    t.fcp.push((starts[k + 1] + j + 1) as u32);
                    t.cc.push((n + 1) as u32);
                }
                _ => {
                    t.fcp.push(0);
                    t.cc.push(0);
                }
            }
        }
    }
    Some(t)
}

/// `.idf` de una columna U$: `u64` con la mitad del numero de palabras, y las palabras de 32 bits (valores + relleno a par con al menos una palabra extra).
pub fn u_idf(values: &[u32]) -> Vec<u8> {
    let words = (values.len() + 2) / 2 * 2;
    let mut o = Vec::with_capacity(8 + words * 4);
    o.extend_from_slice(&((words / 2) as u64).to_le_bytes());
    for v in values {
        o.extend_from_slice(&v.to_le_bytes());
    }
    o.resize(8 + words * 4, 0);
    o
}

/// `.idfmeta` de una columna U$ (176 bytes medidos en Desktop; solo cambian el numero de registros y el numero de `u64` del `.idf`).
pub fn u_idfmeta(rows: usize) -> Vec<u8> {
    const TEMPLATE: &str = "3c313a43500001000000000000003c313a4353000400000000000000000000000000000056ba0a0001000000000000003c313a5353000000000000000000020000000200000002000000ffffffffffffffff0000000000000000000000000000000000000000000000000053533a313e000043533a313e0043503a313e003c313a53444f73003c313a4353444f7300000000000000000003000000000000004353444f733a313e0053444f733a313e00";
    let mut b: Vec<u8> = (0..TEMPLATE.len() / 2)
        .map(|i| u8::from_str_radix(&TEMPLATE[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    b[20..28].copy_from_slice(&(rows as u64).to_le_bytes());
    b[151..159].copy_from_slice(&(((rows + 2) / 2) as u64).to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una sola fecha (DateTableTemplate): 4 nodos con los valores medidos en Desktop.
    #[test]
    fn plantilla_de_una_fecha() {
        let ids = [3u32];
        let ord = [Value::Int(1)];
        let lv: Vec<Level> = (0..4)
            .map(|_| Level {
                ids: &ids,
                order: &ord,
            })
            .collect();
        let t = build_tree(&lv, 1).unwrap();
        assert_eq!(t.mid, vec![3, 3, 3, 3]);
        assert_eq!(t.par, vec![0, 1, 2, 3]);
        assert_eq!(t.fcp, vec![2, 3, 4, 0]);
        assert_eq!(t.cc, vec![2, 2, 2, 0]);
        assert!(t.natural);
        assert_eq!(t.starts, vec![0, 1, 2, 3]);
    }

    #[test]
    fn idf_y_meta_miden_como_desktop() {
        assert_eq!(
            u_idf(&[3, 3, 3, 3]),
            hex("0300000000000000030000000300000003000000030000000000000000000000")
        );
        assert_eq!(u_idf(&vec![0; 383]).len(), 1544);
        assert_eq!(u_idfmeta(4).len(), 176);
        assert_eq!(u_idfmeta(383)[20..22], [0x7f, 0x01]);
        assert_eq!(u_idfmeta(383)[151], 192);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    }
}
