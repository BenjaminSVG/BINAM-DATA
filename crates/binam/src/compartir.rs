//! Informes compartidos, parte sin red ni interfaz (docs/PLAN-COLABORAR.md, apartado 2).
//!
//! Orden de uso: `depurar` (quita credenciales y rutas locales) → `separar` (un archivo por objeto) → subir.
//! Al traer cambios: `unir` la base y lo del otro → `fusionar(base, depurar(mio), suyo)` → `restaurar_local`.
//! Lo que llega de otra persona no es de fiar: ábrelo con `App::open_project_file`, que pide confirmar antes de leer.

use serde_json::{json, Map, Value as Json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// GitHub rechaza archivos de más de 100 MB y la API los envía en base64: se deja margen.
pub(crate) const MAX_ARCHIVO: usize = 50 << 20;
pub(crate) const MAX_TOTAL: usize = 200 << 20;
pub(crate) const MAX_ARCHIVOS: usize = 20_000;
const CARPETA: &str = "objetos/";

/// Cómo se reparte el documento en objetos.
enum Forma {
    /// un solo objeto
    Hoja,
    /// los campos listados van aparte; el resto forma un objeto
    Objeto(&'static [(&'static str, Forma)]),
    /// cada entrada del mapa es un objeto
    Mapa,
    /// cada elemento es un objeto, identificado por estos campos; el orden se guarda aparte
    Lista(&'static [&'static str], &'static Forma),
}

use Forma::{Hoja, Lista, Mapa, Objeto};

const PAGINA: Forma = Objeto(&[("visuals", Lista(&["id"], &Hoja))]);
const DOCUMENTO: Forma = Objeto(&[
    ("tables", Mapa),
    ("measures", Mapa),
    ("calc_groups", Mapa),
    ("relationships", Lista(&["from", "to"], &Hoja)),
    ("queries", Lista(&["name"], &Hoja)),
    ("calcs", Lista(&["kind", "table", "name"], &Hoja)),
    ("report", Objeto(&[("pages", Lista(&["id"], &PAGINA)), ("bookmarks", Lista(&["id"], &Hoja))])),
    ("meta", Objeto(&[
        ("cols", Mapa),
        ("measures", Mapa),
        ("tables", Mapa),
        ("storage", Mapa),
        ("params", Mapa),
        ("hierarchies", Lista(&["table", "name"], &Hoja)),
        ("roles", Lista(&["name"], &Hoja)),
    ])),
]);

/// Ruta de un objeto dentro del documento, p. ej. `["report", "pages", "[\"p1\"]"]`.
pub type Clave = Vec<String>;

fn hija(clave: &[String], nombre: &str) -> Clave {
    let mut c = clave.to_vec();
    c.push(nombre.to_string());
    c
}

/// Identificadores de una lista, o `None` si algún elemento no lo tiene o se repite (entonces la lista va entera).
fn ids(lista: &[Json], campos: &[&str]) -> Option<Vec<String>> {
    let mut vistos = BTreeSet::new();
    lista.iter().map(|e| {
        let o = e.as_object()?;
        let valores: Vec<&Json> = campos.iter().map(|c| o.get(*c).unwrap_or(&Json::Null)).collect();
        let id = json!(valores).to_string();
        (valores.iter().any(|v| !v.is_null()) && vistos.insert(id.clone())).then_some(id)
    }).collect()
}

fn resto(o: &Map<String, Json>, aparte: &[(&str, Forma)]) -> Map<String, Json> {
    o.iter().filter(|(k, _)| aparte.iter().all(|(c, _)| c != k)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

// ---------------------------------------------------------------- separar y unir

/// Nombre de archivo seguro: solo `[a-z0-9-]` más el resumen de la clave, así que no hay rutas, nombres reservados de
/// Windows (nunca es solo `con` o `nul`) ni choques por mayúsculas.
fn nombre_archivo(clave: &[String]) -> String {
    let mut legible = String::new();
    for c in clave.iter().flat_map(|s| s.chars().chain(['-'])) {
        if c.is_ascii_alphanumeric() {
            legible.push(c.to_ascii_lowercase());
        } else if !legible.ends_with('-') && !legible.is_empty() {
            legible.push('-');
        }
        if legible.len() >= 60 {
            break;
        }
    }
    let resumen: String = Sha256::digest(json!(clave).to_string().as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let legible = legible.trim_matches('-');
    let legible = if legible.is_empty() { "informe" } else { legible };
    format!("{CARPETA}{legible}-{resumen}.json")
}

type Archivos = BTreeMap<String, Vec<u8>>;

fn escribir(clave: &[String], tipo: &str, valor: Json, out: &mut Archivos) -> Result<(), String> {
    let mut archivo = json!({ "k": clave });
    archivo[tipo] = valor;
    let bytes = archivo.to_string().into_bytes();
    if bytes.len() > MAX_ARCHIVO {
        return Err(format!("El objeto {} supera {} MB y no se puede compartir.", clave.join("/"), MAX_ARCHIVO >> 20));
    }
    if out.len() >= MAX_ARCHIVOS {
        return Err(format!("El informe tiene más de {MAX_ARCHIVOS} objetos."));
    }
    out.insert(nombre_archivo(clave), bytes);
    Ok(())
}

fn repartir(forma: &Forma, clave: &[String], v: &Json, out: &mut Archivos) -> Result<(), String> {
    match (forma, v) {
        (Objeto(campos), Json::Object(o)) => {
            escribir(clave, "propio", Json::Object(resto(o, campos)), out)?;
            for (campo, f) in campos.iter() {
                if let Some(x) = o.get(*campo) {
                    repartir(f, &hija(clave, campo), x, out)?;
                }
            }
        }
        (Mapa, Json::Object(o)) => {
            escribir(clave, "mapa", json!(true), out)?;
            for (k, x) in o {
                escribir(&hija(clave, k), "v", x.clone(), out)?;
            }
        }
        (Lista(campos, f), Json::Array(a)) => match ids(a, campos) {
            Some(orden) => {
                escribir(clave, "orden", json!(orden), out)?;
                for (id, x) in orden.iter().zip(a) {
                    repartir(f, &hija(clave, id), x, out)?;
                }
            }
            None => escribir(clave, "v", v.clone(), out)?,
        },
        _ => escribir(clave, "v", v.clone(), out)?,
    }
    Ok(())
}

/// Reparte un documento `.binam` en `ruta relativa → contenido`. Las rutas usan `/` y están todas en `objetos/`.
pub fn separar(documento: &Json) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = Archivos::new();
    repartir(&DOCUMENTO, &[], documento, &mut out)?;
    if out.values().map(Vec::len).sum::<usize>() > MAX_TOTAL {
        return Err(format!("El informe supera {} MB y no se puede compartir.", MAX_TOTAL >> 20));
    }
    Ok(out)
}

type Objetos = BTreeMap<Clave, (String, Json)>;

fn armar(forma: &Forma, clave: &[String], objetos: &mut Objetos) -> Result<Json, String> {
    let mal = || format!("Falta o sobra un objeto en {}.", clave.join("/"));
    let (tipo, valor) = objetos.remove(clave).ok_or_else(mal)?;
    Ok(match (forma, tipo.as_str(), valor) {
        (_, "v", v) => v,
        (Objeto(campos), "propio", Json::Object(mut o)) => {
            for (campo, f) in campos.iter() {
                let c = hija(clave, campo);
                if objetos.contains_key(&c) {
                    if o.insert(campo.to_string(), armar(f, &c, objetos)?).is_some() {
                        return Err(mal());
                    }
                }
            }
            Json::Object(o)
        }
        (Mapa, "mapa", _) => {
            let entradas: Vec<Clave> = objetos.range(clave.to_vec()..)
                .take_while(|(c, _)| c.starts_with(clave))
                .filter(|(c, _)| c.len() == clave.len() + 1)
                .map(|(c, _)| c.clone())
                .collect();
            let mut o = Map::new();
            for c in entradas {
                let v = armar(&Hoja, &c, objetos)?;
                o.insert(c[clave.len()].clone(), v);
            }
            Json::Object(o)
        }
        (Lista(_, f), "orden", Json::Array(orden)) => Json::Array(
            orden.iter().map(|id| armar(f, &hija(clave, id.as_str().ok_or_else(mal)?), objetos)).collect::<Result<_, _>>()?,
        ),
        _ => return Err(mal()),
    })
}

/// Inverso de `separar`. Rechaza nombres que no correspondan a su contenido, objetos sueltos y tamaños excesivos.
pub fn unir(archivos: &BTreeMap<String, Vec<u8>>) -> Result<Json, String> {
    if archivos.len() > MAX_ARCHIVOS {
        return Err(format!("El informe recibido tiene más de {MAX_ARCHIVOS} objetos."));
    }
    if archivos.values().any(|b| b.len() > MAX_ARCHIVO) || archivos.values().map(Vec::len).sum::<usize>() > MAX_TOTAL {
        return Err("El informe recibido es demasiado grande.".into());
    }
    let mut objetos = Objetos::new();
    for (ruta, bytes) in archivos {
        let mal = || format!("Objeto no válido en el informe recibido: {}", ruta.chars().take(120).collect::<String>().escape_default());
        let Ok(Json::Object(mut o)) = serde_json::from_slice::<Json>(bytes) else { return Err(mal()) };
        let clave: Clave = o.remove("k").and_then(|k| serde_json::from_value(k).ok()).ok_or_else(mal)?;
        let mut campos = o.into_iter();
        let (Some(contenido), None) = (campos.next(), campos.next()) else { return Err(mal()) };
        if nombre_archivo(&clave) != *ruta {
            return Err(mal());
        }
        objetos.insert(clave, contenido);
    }
    let documento = armar(&DOCUMENTO, &[], &mut objetos)?;
    if !objetos.is_empty() {
        return Err("El informe recibido tiene objetos que no pertenecen a él.".into());
    }
    Ok(documento)
}

// ---------------------------------------------------------------- fusión de tres vías

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lado {
    Mio,
    Suyo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conflicto {
    /// Objeto en disputa; termina en `#orden` cuando ambos reordenaron la misma lista.
    pub clave: Clave,
    /// `None` = lo borré (o nunca lo tuve)
    pub mio: Option<Json>,
    pub suyo: Option<Json>,
}

struct Fusion<'a> {
    elecciones: &'a BTreeMap<Clave, Lado>,
    conflictos: Vec<Conflicto>,
}

impl Fusion<'_> {
    fn disputa(&mut self, clave: &[String], mio: Option<&Json>, suyo: Option<&Json>) -> Lado {
        match self.elecciones.get(clave) {
            Some(lado) => *lado,
            None => {
                self.conflictos.push(Conflicto { clave: clave.to_vec(), mio: mio.cloned(), suyo: suyo.cloned() });
                Lado::Mio
            }
        }
    }

    fn valor(&mut self, forma: &Forma, clave: &[String], base: Option<&Json>, mio: Option<&Json>, suyo: Option<&Json>) -> Option<Json> {
        if mio == suyo || suyo == base {
            return mio.cloned();
        }
        if mio == base {
            return suyo.cloned();
        }
        // los dos cambiaron algo dentro: en un contenedor presente en ambos se mira objeto a objeto
        match (forma, mio, suyo) {
            (Objeto(campos), Some(Json::Object(m)), Some(Json::Object(s))) => {
                let b = base.and_then(Json::as_object);
                let propio = |o: &Map<String, Json>| Json::Object(resto(o, campos));
                let (pb, pm, ps) = (b.map(propio), propio(m), propio(s));
                let mut out = match self.valor(&Hoja, clave, pb.as_ref(), Some(&pm), Some(&ps)) {
                    Some(Json::Object(o)) => o,
                    _ => Map::new(),
                };
                for (campo, f) in campos.iter() {
                    if let Some(v) = self.valor(f, &hija(clave, campo), b.and_then(|b| b.get(*campo)), m.get(*campo), s.get(*campo)) {
                        out.insert(campo.to_string(), v);
                    }
                }
                Some(Json::Object(out))
            }
            (Mapa, Some(Json::Object(m)), Some(Json::Object(s))) => {
                let b = base.and_then(Json::as_object);
                let claves: BTreeSet<&String> = b.into_iter().flat_map(Map::keys).chain(m.keys()).chain(s.keys()).collect();
                let mut out = Map::new();
                for k in claves {
                    if let Some(v) = self.valor(&Hoja, &hija(clave, k), b.and_then(|b| b.get(k)), m.get(k), s.get(k)) {
                        out.insert(k.clone(), v);
                    }
                }
                Some(Json::Object(out))
            }
            (Lista(campos, f), Some(Json::Array(m)), Some(Json::Array(s))) => {
                let vacia = vec![];
                let b = base.and_then(Json::as_array).unwrap_or(&vacia);
                let (Some(ib), Some(im), Some(is)) = (ids(b, campos), ids(m, campos), ids(s, campos)) else {
                    return self.entero(clave, mio, suyo);
                };
                let indice = |i: &[String], a: &[Json]| -> BTreeMap<String, Json> { i.iter().cloned().zip(a.iter().cloned()).collect() };
                let (vb, vm, vs) = (indice(&ib, b), indice(&im, m), indice(&is, s));
                let claves: BTreeSet<&String> = vb.keys().chain(vm.keys()).chain(vs.keys()).collect();
                let mut quedan = BTreeMap::new();
                for id in claves {
                    if let Some(v) = self.valor(f, &hija(clave, id), vb.get(id), vm.get(id), vs.get(id)) {
                        quedan.insert(id.clone(), v);
                    }
                }
                let orden = self.orden(clave, &ib, &im, &is, &quedan);
                Some(Json::Array(orden.iter().filter_map(|id| quedan.remove(id)).collect()))
            }
            _ => self.entero(clave, mio, suyo),
        }
    }

    fn entero(&mut self, clave: &[String], mio: Option<&Json>, suyo: Option<&Json>) -> Option<Json> {
        match self.disputa(clave, mio, suyo) {
            Lado::Mio => mio.cloned(),
            Lado::Suyo => suyo.cloned(),
        }
    }

    fn orden(&mut self, clave: &[String], base: &[String], mio: &[String], suyo: &[String], quedan: &BTreeMap<String, Json>) -> Vec<String> {
        let comunes: BTreeSet<&String> = base.iter().filter(|i| mio.contains(i) && suyo.contains(i)).collect();
        let sobre = |l: &[String]| l.iter().filter(|i| comunes.contains(i)).cloned().collect::<Vec<_>>();
        let (b, m, s) = (sobre(base), sobre(mio), sobre(suyo));
        let lado = if m == s || s == b {
            Lado::Mio
        } else if m == b {
            Lado::Suyo
        } else {
            self.disputa(&hija(clave, "#orden"), Some(&json!(mio)), Some(&json!(suyo)))
        };
        let (primero, segundo) = if lado == Lado::Mio { (mio, suyo) } else { (suyo, mio) };
        let mut out: Vec<String> = primero.iter().filter(|i| quedan.contains_key(*i)).cloned().collect();
        for (n, id) in segundo.iter().enumerate() {
            if !quedan.contains_key(id) || out.contains(id) {
                continue;
            }
            // detrás de su anterior, y detrás de lo que el otro lado añadió en el mismo hueco
            let donde = match segundo[..n].iter().rev().find_map(|a| out.iter().position(|x| x == a)) {
                Some(p) => p + 1 + out[p + 1..].iter().take_while(|x| !segundo.contains(x)).count(),
                None => 0,
            };
            out.insert(donde, id.clone());
        }
        out
    }
}

/// Une lo mío y lo suyo partiendo de `base`. Si el mismo objeto cambió en los dos lados (o uno lo borró y otro lo
/// editó) devuelve todos los conflictos; se vuelve a llamar con un lado elegido para cada clave. Nunca pisa en silencio.
pub fn fusionar(base: &Json, mio: &Json, suyo: &Json, elecciones: &BTreeMap<Clave, Lado>) -> Result<Json, Vec<Conflicto>> {
    let mut f = Fusion { elecciones, conflictos: vec![] };
    let out = f.valor(&DOCUMENTO, &[], Some(base), Some(mio), Some(suyo)).unwrap_or(Json::Null);
    if f.conflictos.is_empty() {
        Ok(out)
    } else {
        Err(f.conflictos)
    }
}

// ---------------------------------------------------------------- credenciales y rutas locales

const MARCA: &str = "RUTA_LOCAL";

fn es_secreto(nombre: &str) -> bool {
    let n: String = nombre.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    matches!(n.as_str(), "uid" | "user" | "userid" | "username" | "usuario" | "key" | "sig" | "auth" | "code")
        || ["password", "passwd", "pwd", "contrase", "secret", "token", "accesskey", "accountkey", "apikey", "sharedaccess", "authorization", "cookie", "credential"]
            .iter()
            .any(|s| n.contains(s))
}

fn es_ruta_local(s: &str) -> bool {
    let b = s.as_bytes();
    let unidad = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let l = s.to_ascii_lowercase();
    unidad || ["\\\\", "file:", "/users/", "/home/", "~/", "~\\", "%userprofile%"].iter().any(|p| l.starts_with(p))
}

fn marcar(ruta: &str) -> String {
    match ruta.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next() {
        Some(f) if !f.is_empty() && !f.contains(':') => format!("{MARCA}\\{f}"),
        _ => MARCA.to_string(),
    }
}

/// Cambia `C:\Users\<nombre>`, `/Users/<nombre>` o `/home/<nombre>` por la marca, esté donde esté dentro del texto.
pub(crate) fn sin_perfil(s: &str) -> String {
    let l = s.to_ascii_lowercase();
    let mut out = String::new();
    let mut hecho = 0;
    let mut i = 0;
    while i < l.len() {
        let t = &l.as_bytes()[i..];
        let windows = t.len() > 9 && t[0].is_ascii_alphabetic() && t[1] == b':' && matches!(&t[2..9], [b'\\' | b'/', b'u', b's', b'e', b'r', b's', b'\\' | b'/']);
        let antes = &l.as_bytes()[..i];
        let unix = (antes.is_empty() || matches!(antes.last(), Some(b' ' | b'"' | b'\'')) || antes.ends_with(b"file://"))
            && (t.starts_with(b"/users/") || t.starts_with(b"/home/"));
        let prefijo = if windows { 9 } else if unix { if t.starts_with(b"/home/") { 6 } else { 7 } } else { 0 };
        if prefijo == 0 {
            i += 1;
            continue;
        }
        let fin = t[prefijo..].iter().position(|c| matches!(c, b'\\' | b'/' | b'"' | b'\'' | b';' | b'\n')).unwrap_or(t.len() - prefijo);
        out.push_str(&s[hecho..i]);
        out.push_str(MARCA);
        i += prefijo + fin;
        hecho = i;
    }
    out.push_str(&s[hecho..]);
    out
}

/// Quita usuario:clave y parámetros secretos de una URL.
fn url_limpia(s: &str) -> Option<String> {
    let (esquema, resto) = s.split_once("://")?;
    let fin = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let (host, mut cola) = (&resto[..fin], resto[fin..].to_string());
    let host = host.rsplit_once('@').map_or(host, |x| x.1);
    if let Some((ruta, consulta)) = resto[fin..].split_once('?') {
        let (consulta, fragmento) = consulta.split_at(consulta.find('#').unwrap_or(consulta.len()));
        let quedan: Vec<&str> = consulta.split('&').filter(|p| {
            !url::form_urlencoded::parse(p.as_bytes()).any(|(nombre, _)| es_secreto(&nombre))
        }).collect();
        cola = if quedan.is_empty() { ruta.to_string() } else { format!("{ruta}?{}", quedan.join("&")) };
        cola.push_str(fragmento);
    }
    Some(format!("{esquema}://{host}{cola}"))
}

/// El texto de un literal M ya sin credenciales ni rutas locales.
fn literal_limpio(s: &str) -> String {
    if es_ruta_local(s) {
        return marcar(s);
    }
    let partes = pq_m::odbc_split(s);
    if s.contains('=') && !s.contains("://") && partes.iter().any(|(k, v)| es_secreto(k) || es_ruta_local(v)) {
        return partes.iter().filter(|(k, _)| !es_secreto(k)).map(|(k, v)| {
            let v = if es_ruta_local(v) { marcar(v) } else { v.clone() };
            if v.is_empty() {
                k.clone()
            } else if v.contains(';') || k.eq_ignore_ascii_case("driver") {
                format!("{k}={{{}}}", v.replace('}', "}}"))
            } else {
                format!("{k}={v}")
            }
        }).collect::<Vec<_>>().join(";");
    }
    sin_perfil(&url_limpia(s).unwrap_or_else(|| s.to_string()))
}

/// Limpia los literales de una consulta M. `todo_secreto`: la consulta se llama como una credencial (un parámetro).
fn m_limpio(m: &str, todo_secreto: bool) -> String {
    let c: Vec<char> = m.chars().collect();
    let mut out = String::new();
    // los dos últimos elementos, para reconocer `Password = "..."` y `#"X-Api-Key" = "..."`
    let (mut nombre, mut igual) = (String::new(), false);
    let mut i = 0;
    while i < c.len() {
        let desde = i;
        if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            out.push_str(&sin_perfil(&c[desde..i].iter().collect::<String>()));
        } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i < c.len() && !(c[i - 1] == '*' && c[i] == '/' && i > desde + 2) {
                i += 1;
            }
            i = (i + 1).min(c.len());
            out.push_str(&sin_perfil(&c[desde..i].iter().collect::<String>()));
        } else if c[i] == '"' {
            let identificador = out.ends_with('#');
            let mut texto = String::new();
            i += 1;
            while i < c.len() {
                if c[i] == '"' {
                    if c.get(i + 1) != Some(&'"') {
                        break;
                    }
                    i += 1;
                }
                texto.push(c[i]);
                i += 1;
            }
            i = (i + 1).min(c.len());
            if identificador {
                (nombre, igual) = (texto, false);
                out.extend(&c[desde..i]);
                continue;
            }
            let secreto = !texto.is_empty() && (todo_secreto || (igual && es_secreto(&nombre)));
            let limpio = if secreto { String::new() } else { literal_limpio(&texto) };
            if limpio == texto {
                out.extend(&c[desde..i]);
            } else {
                out.push('"');
                out.push_str(&limpio.replace('"', "\"\""));
                out.push('"');
            }
            (nombre, igual) = (String::new(), false);
        } else if c[i].is_alphanumeric() || c[i] == '_' {
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            (nombre, igual) = (c[desde..i].iter().collect(), false);
            out.push_str(&nombre);
        } else {
            if c[i] == '=' {
                igual = true;
            } else if !c[i].is_whitespace() && c[i] != '#' {
                (nombre, igual) = (String::new(), false);
            }
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

fn limpiar_textos(v: &mut Json, donde: &str, quitado: &mut BTreeSet<String>) {
    match v {
        Json::String(s) => {
            let limpio = sin_perfil(s);
            if limpio != *s {
                quitado.insert(format!("{donde}: ruta del perfil de usuario"));
                *s = limpio;
            }
        }
        Json::Array(a) => a.iter_mut().for_each(|x| limpiar_textos(x, donde, quitado)),
        Json::Object(o) => o.iter_mut().for_each(|(k, x)| limpiar_textos(x, &format!("{donde}.{k}"), quitado)),
        _ => {}
    }
}

fn limpiar_m(v: &mut Json, secreto: bool, donde: String, quitado: &mut BTreeSet<String>) {
    let Some(m) = v.as_str() else { return };
    let limpio = m_limpio(m, secreto);
    if limpio != m {
        quitado.insert(format!("{donde}: credenciales o rutas locales"));
        *v = Json::String(limpio);
    }
}

/// Copia para compartir y la lista de campos que se quitaron o cambiaron. Se quita:
/// - `load`: estado de la última carga, con mensajes de error del equipo;
/// - en las consultas M (`queries[].m` y `meta.storage.*.partitions[].source`): contraseñas, usuarios, claves y tokens
///   (cadenas de conexión, registros, cabeceras y URL) y rutas locales (queda `RUTA_LOCAL\archivo`);
/// - en cualquier texto, datos incluidos: la carpeta del perfil (`C:\Users\nombre`).
///
/// No se detecta un secreto suelto en un parámetro con un nombre cualquiera.
pub fn depurar(documento: &Json) -> (Json, Vec<String>) {
    let mut d = documento.clone();
    let mut quitado = BTreeSet::new();
    if d.as_object_mut().and_then(|o| o.remove("load")).is_some_and(|l| l.as_object().is_none_or(|l| !l.is_empty())) {
        quitado.insert("load: estado de la última carga".to_string());
    }
    for q in d.get_mut("queries").and_then(Json::as_array_mut).into_iter().flatten() {
        let nombre = q["name"].as_str().unwrap_or("").to_string();
        if let Some(m) = q.get_mut("m") {
            limpiar_m(m, es_secreto(&nombre), format!("queries[{nombre}].m"), &mut quitado);
        }
    }
    let almacen = d.get_mut("meta").and_then(|m| m.get_mut("storage")).and_then(Json::as_object_mut);
    for (tabla, s) in almacen.into_iter().flatten() {
        for p in s.get_mut("partitions").and_then(Json::as_array_mut).into_iter().flatten() {
            if let Some(m) = p.get_mut("source") {
                limpiar_m(m, false, format!("meta.storage.{tabla}.partitions.source"), &mut quitado);
            }
        }
    }
    for visual in visuales_del_informe(&mut d) {
        let Some(accion) = visual.get_mut("action") else { continue };
        if accion.get("type").and_then(Json::as_str) != Some("url") {
            continue;
        }
        let Some(destino) = accion.get_mut("target") else { continue };
        if let Some(url) = destino.as_str().and_then(url_limpia) {
            if destino.as_str() != Some(url.as_str()) {
                *destino = Json::String(url);
                quitado.insert("report.pages.visuals.action: credenciales en enlaces".to_string());
            }
        }
    }
    limpiar_textos(&mut d, "documento", &mut quitado);
    (d, quitado.into_iter().collect())
}

fn devolver(forma: &Forma, nuevo: &Json, original: &Json, depurado: &Json) -> Json {
    if nuevo == depurado {
        return original.clone();
    }
    match (forma, nuevo, original, depurado) {
        (Lista(campos, f), Json::Array(n), Json::Array(o), Json::Array(d)) => {
            let (Some(i_n), Some(i_d)) = (ids(n, campos), ids(d, campos)) else { return nuevo.clone() };
            Json::Array(n.iter().zip(i_n).map(|(x, id)| match i_d.iter().position(|y| *y == id) {
                Some(p) if p < o.len() => devolver(f, x, &o[p], &d[p]),
                _ => x.clone(),
            }).collect())
        }
        (_, Json::Object(n), Json::Object(o), Json::Object(d)) => {
            let campo = |k: &str| match forma {
                Objeto(c) => c.iter().find(|x| x.0 == k).map_or(&Hoja, |x| &x.1),
                _ => &Hoja,
            };
            let mut out: Map<String, Json> = n.iter().map(|(k, x)| {
                let v = match (o.get(k), d.get(k)) {
                    (Some(o), Some(d)) => devolver(campo(k), x, o, d),
                    _ => x.clone(),
                };
                (k.clone(), v)
            }).collect();
            // lo que `depurar` quitó sigue en mi equipo
            for (k, x) in o.iter().filter(|(k, _)| !d.contains_key(*k)) {
                out.entry(k.clone()).or_insert_with(|| x.clone());
            }
            Json::Object(out)
        }
        _ => nuevo.clone(),
    }
}

/// Tras fusionar, recupera mis credenciales y rutas en todo lo que quedó igual a mi copia depurada.
pub fn restaurar_local(fusionado: &Json, local: &Json) -> Json {
    devolver(&DOCUMENTO, fusionado, local, &depurar(local).0)
}

/// Descarta el estado de ejecución que el navegador mantiene fuera del informe guardado.
pub(crate) fn quitar_estado_visual(documento: &mut Json) {
    for visual in visuales_del_informe(documento) {
        visual.retain(|k, _| !k.starts_with('_'));
    }
}

fn visuales_del_informe(documento: &mut Json) -> impl Iterator<Item = &mut Map<String, Json>> {
    documento.get_mut("report").and_then(|r| r.get_mut("pages")).and_then(Json::as_array_mut)
        .into_iter().flatten()
        .filter_map(|pagina| pagina.get_mut("visuals").and_then(Json::as_array_mut))
        .flatten().filter_map(Json::as_object_mut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn informe() -> Json {
        json!({
            "openbi": 1, "name": "Ventas",
            "tables": { "Ventas": { "columns": [{ "name": "n", "dtype": "number", "values": [1, 2.5, null] }] }, "CON": { "columns": [] } },
            "relationships": [{ "from": ["Ventas", "n"], "to": ["CON", "n"], "active": true, "both": false }],
            "measures": { "Total": { "home": "Ventas", "expression": "SUM(Ventas[n])" }, "total ../x": { "home": "Ventas", "expression": "1" } },
            "calc_groups": {},
            "queries": [{ "name": "Ventas", "m": "let a = 1 in a" }],
            "calcs": [{ "kind": "table", "name": "T", "expr": "{1}" }],
            "meta": { "culture": "es-ES", "cols": { "Ventas[n]": { "hidden": true } }, "hierarchies": [] },
            "report": { "pages": [
                { "id": "p1", "name": "Uno", "visuals": [{ "id": "a", "x": 0 }, { "id": "b", "x": 1 }] },
                { "id": "p2", "name": "Dos", "visuals": [] },
            ] },
        })
    }

    fn sin_elegir() -> BTreeMap<Clave, Lado> {
        BTreeMap::new()
    }

    fn visuales(d: &Json) -> Vec<&str> {
        d["report"]["pages"][0]["visuals"].as_array().unwrap().iter().map(|v| v["id"].as_str().unwrap()).collect()
    }

    fn anadir_visual(d: &mut Json, id: &str) {
        d["report"]["pages"][0]["visuals"].as_array_mut().unwrap().push(json!({ "id": id }));
    }

    #[test]
    fn ida_y_vuelta_identica() {
        let d = informe();
        let vuelta = unir(&separar(&d).unwrap()).unwrap();
        assert_eq!(vuelta, d);
        assert_eq!(vuelta.to_string(), d.to_string());
    }

    #[test]
    fn ida_y_vuelta_del_ejemplo() {
        let d: Json = serde_json::from_str(include_str!("../samples/ventas.binam.json")).unwrap();
        assert_eq!(unir(&separar(&d).unwrap()).unwrap(), d);
    }

    #[test]
    fn ida_y_vuelta_de_formas_raras() {
        for d in [
            json!({}),
            json!([1, 2]),
            json!({ "tables": [], "measures": null, "queries": {}, "report": { "pages": [] } }),
            json!({ "report": { "pages": [{ "id": "p" }, { "id": "p" }] }, "queries": [{ "m": "sin nombre" }, 3] }),
        ] {
            assert_eq!(unir(&separar(&d).unwrap()).unwrap(), d);
        }
    }

    #[test]
    fn un_archivo_por_objeto() {
        let antes = separar(&informe()).unwrap();
        let mut d = informe();
        d["report"]["pages"][0]["visuals"][1]["x"] = json!(9);
        let despues = separar(&d).unwrap();
        assert_eq!(antes.keys().collect::<Vec<_>>(), despues.keys().collect::<Vec<_>>());
        assert_eq!(antes.iter().filter(|(k, v)| despues[*k] != **v).count(), 1);
    }

    #[test]
    fn nombres_seguros() {
        let mut d = informe();
        for n in ["..", "../../x", "C:\\x", "NUL", "nul", "a.", "A", "a", "ñ/😀"] {
            d["measures"][n] = json!({});
        }
        d["measures"]["x".repeat(500)] = json!({});
        let archivos = separar(&d).unwrap();
        let mut vistos = BTreeSet::new();
        for ruta in archivos.keys() {
            let nombre = ruta.strip_prefix(CARPETA).unwrap().strip_suffix(".json").unwrap();
            assert!(nombre.len() < 100 && nombre.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{ruta}");
            assert!(nombre.contains('-') && vistos.insert(nombre.to_lowercase()), "{ruta}");
        }
        assert_eq!(unir(&archivos).unwrap(), d);
    }

    #[test]
    fn rechaza_lo_manipulado() {
        let bueno = separar(&informe()).unwrap();
        for ruta in ["../fuera.json", "objetos/../../x.json", "C:\\x.json", "objetos/CON"] {
            let mut a = bueno.clone();
            let primero = a.keys().next().unwrap().clone();
            let bytes = a.remove(&primero).unwrap();
            a.insert(ruta.into(), bytes);
            assert!(unir(&a).is_err(), "{ruta}");
        }
        let mut suelto = bueno.clone();
        let clave = vec!["inventado".to_string()];
        suelto.insert(nombre_archivo(&clave), json!({ "k": clave, "v": 1 }).to_string().into_bytes());
        assert!(unir(&suelto).is_err());
        let mut falta = bueno.clone();
        falta.remove(&nombre_archivo(&["report".into()]));
        assert!(unir(&falta).is_err());
        let mut roto = bueno;
        *roto.values_mut().next().unwrap() = b"no es json".to_vec();
        assert!(unir(&roto).is_err());
    }

    #[test]
    fn limites() {
        let muchos: Map<String, Json> = (0..=MAX_ARCHIVOS).map(|i| (format!("m{i}"), json!(1))).collect();
        assert!(separar(&json!({ "measures": muchos })).is_err());
        assert!(separar(&json!({ "name": "x".repeat(MAX_ARCHIVO) })).is_err());
        let grande: Archivos = [("objetos/a.json".to_string(), vec![b' '; MAX_ARCHIVO + 1])].into();
        assert!(unir(&grande).is_err());
        let demasiados: Archivos = (0..=MAX_ARCHIVOS).map(|i| (format!("{i}"), vec![])).collect();
        assert!(unir(&demasiados).is_err());
    }

    #[test]
    fn cambios_en_objetos_distintos_se_unen_solos() {
        let base = informe();
        let (mut mio, mut suyo) = (base.clone(), base.clone());
        mio["report"]["pages"][0]["visuals"][0]["x"] = json!(5);
        anadir_visual(&mut mio, "mio");
        mio["measures"]["Mía"] = json!({ "expression": "1" });
        suyo["report"]["pages"][0]["visuals"][1]["x"] = json!(7);
        anadir_visual(&mut suyo, "suyo");
        suyo["report"]["pages"][1]["name"] = json!("Segunda");
        suyo["measures"].as_object_mut().unwrap().remove("total ../x");
        let d = fusionar(&base, &mio, &suyo, &sin_elegir()).unwrap();
        assert_eq!(visuales(&d), ["a", "b", "mio", "suyo"]);
        assert_eq!(d["report"]["pages"][0]["visuals"][0]["x"], 5);
        assert_eq!(d["report"]["pages"][0]["visuals"][1]["x"], 7);
        assert_eq!(d["report"]["pages"][1]["name"], "Segunda");
        assert!(d["measures"]["Mía"].is_object() && d["measures"]["total ../x"].is_null());
    }

    #[test]
    fn sin_cambios_de_un_lado_gana_el_otro() {
        let base = informe();
        let mut otro = base.clone();
        otro["name"] = json!("Nuevo");
        assert_eq!(fusionar(&base, &base, &otro, &sin_elegir()).unwrap(), otro);
        assert_eq!(fusionar(&base, &otro, &base, &sin_elegir()).unwrap(), otro);
        assert_eq!(fusionar(&base, &otro, &otro, &sin_elegir()).unwrap(), otro);
    }

    #[test]
    fn mismo_objeto_es_conflicto_y_se_elige() {
        let base = informe();
        let (mut mio, mut suyo) = (base.clone(), base.clone());
        mio["measures"]["Total"]["expression"] = json!("1");
        suyo["measures"]["Total"]["expression"] = json!("2");
        let c = fusionar(&base, &mio, &suyo, &sin_elegir()).unwrap_err();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].clave, ["measures", "Total"]);
        for (lado, esperado) in [(Lado::Mio, "1"), (Lado::Suyo, "2")] {
            let d = fusionar(&base, &mio, &suyo, &[(c[0].clave.clone(), lado)].into()).unwrap();
            assert_eq!(d["measures"]["Total"]["expression"], esperado);
        }
    }

    #[test]
    fn borrar_contra_editar_es_conflicto() {
        let base = informe();
        let (mut mio, mut suyo) = (base.clone(), base.clone());
        // yo borro la página entera; el otro edita un visual de ella
        mio["report"]["pages"].as_array_mut().unwrap().remove(0);
        suyo["report"]["pages"][0]["visuals"][0]["x"] = json!(3);
        let c = fusionar(&base, &mio, &suyo, &sin_elegir()).unwrap_err();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].clave, ["report", "pages", "[\"p1\"]"]);
        assert!(c[0].mio.is_none() && c[0].suyo.is_some());
        let d = fusionar(&base, &mio, &suyo, &[(c[0].clave.clone(), Lado::Suyo)].into()).unwrap();
        assert_eq!(d, suyo);
        let d = fusionar(&base, &mio, &suyo, &[(c[0].clave.clone(), Lado::Mio)].into()).unwrap();
        assert_eq!(d, mio);
        // y al revés
        assert_eq!(fusionar(&base, &suyo, &mio, &sin_elegir()).unwrap_err().len(), 1);
    }

    #[test]
    fn orden_reordenado_por_uno_o_por_los_dos() {
        let mut base = informe();
        anadir_visual(&mut base, "c");
        let ordenar = |i: [usize; 3]| {
            let mut d = base.clone();
            let v = d["report"]["pages"][0]["visuals"].as_array().unwrap().clone();
            d["report"]["pages"][0]["visuals"] = json!(i.map(|n| v[n].clone()));
            d
        };
        let (mio, mut suyo) = (ordenar([1, 0, 2]), base.clone());
        anadir_visual(&mut suyo, "d");
        assert_eq!(visuales(&fusionar(&base, &mio, &suyo, &sin_elegir()).unwrap()), ["b", "a", "c", "d"]);
        let suyo = ordenar([2, 0, 1]);
        let c = fusionar(&base, &mio, &suyo, &sin_elegir()).unwrap_err();
        assert_eq!(c[0].clave.last().unwrap(), "#orden");
        let d = fusionar(&base, &mio, &suyo, &[(c[0].clave.clone(), Lado::Suyo)].into()).unwrap();
        assert_eq!(visuales(&d), ["c", "a", "b"]);
    }

    #[test]
    fn depurar_quita_credenciales_y_rutas() {
        let mut d = informe();
        d["load"] = json!({ "Ventas": { "status": "error", "message": "C:\\Users\\ana\\x" } });
        d["queries"] = json!([
            { "name": "a", "m": r#"Excel.Workbook(File.Contents("C:\Users\ana\Desktop\ventas.xlsx"))"# },
            { "name": "b", "m": r#"Odbc.Query("Driver={X};Server=s;UID=ana;PWD=hunter2;DBQ=D:\datos\b.db", "select 1")"# },
            { "name": "c", "m": r#"Web.Contents("https://ana:hunter2@api.example/v1?page=2&api_key=hunter2", [Headers=[#"X-API-Key"="hunter2", Authorization="Bearer hunter2", Accept="text/csv"]])"# },
            { "name": "ApiToken", "m": r#""hunter2" meta [IsParameterQuery=true]"# },
            { "name": "d", "m": "// en /home/ana/notas\nFolder.Files(\"\\\\servidor\\ana\\carpeta\\\")" },
        ]);
        d["tables"]["CON"] = json!({ "columns": [{ "name": "ruta", "values": ["C:\\Users\\ana\\a.csv"] }] });
        let (limpio, quitado) = depurar(&d);
        let texto = limpio.to_string();
        for secreto in ["hunter2", "ana", "D:\\\\datos", "servidor"] {
            assert!(!texto.contains(secreto), "{secreto}: {texto}");
        }
        for queda in ["RUTA_LOCAL\\\\ventas.xlsx", "RUTA_LOCAL\\\\b.db", "Server=s", "page=2", "https://api.example/v1", "text/csv"] {
            assert!(texto.contains(queda), "{queda}: {texto}");
        }
        assert!(limpio["load"].is_null());
        for campo in ["load", "queries[a].m", "queries[b].m", "queries[c].m", "queries[ApiToken].m", "queries[d].m", "documento.tables.CON"] {
            assert!(quitado.iter().any(|q| q.starts_with(campo)), "{campo}: {quitado:?}");
        }
    }

    #[test]
    fn depurar_no_toca_un_informe_limpio() {
        let mut d = informe();
        d["queries"][0]["m"] = json!(r#"let u = Web.Contents("https://example.org/home/a.csv"), #"Paso ""1""" = "a=b" in u"#);
        let (limpio, quitado) = depurar(&d);
        assert_eq!(limpio, d);
        assert!(quitado.is_empty(), "{quitado:?}");
    }

    #[test]
    fn depurar_decodifica_nombres_de_credenciales_en_url() {
        assert_eq!(
            url_limpia("https://example.org/v?%74oken=secreto&page=2#seccion").as_deref(),
            Some("https://example.org/v?page=2#seccion"),
        );
    }

    #[test]
    fn depurar_quita_credenciales_de_acciones_web() {
        let mut d = json!({"report": {"pages": [{"visuals": [{
            "action": {"type": "url", "target": "https://ana:secreto@example.org/?sig=privada&page=2"}
        }]}]}});
        let (limpio, quitado) = depurar(&d);
        assert_eq!(limpio["report"]["pages"][0]["visuals"][0]["action"]["target"], "https://example.org/?page=2");
        assert_eq!(quitado.len(), 1);
        assert_eq!(restaurar_local(&limpio, &d), d);
        d["report"]["pages"][0]["visuals"][0]["action"]["target"] = json!("https://example.org/?page=2");
        assert_eq!(limpio, d);
    }

    #[test]
    fn traer_cambios_conserva_mis_rutas() {
        let mut local = informe();
        local["load"] = json!({ "Ventas": { "status": "ok" } });
        local["queries"][0]["m"] = json!(r#"File.Contents("C:\Users\ana\ventas.csv")"#);
        let base = depurar(&local).0;
        let mut suyo = base.clone();
        suyo["name"] = json!("Renombrado");
        suyo["queries"].as_array_mut().unwrap().push(json!({ "name": "Otra", "m": "1" }));
        let fusionado = fusionar(&base, &depurar(&local).0, &suyo, &sin_elegir()).unwrap();
        let d = restaurar_local(&fusionado, &local);
        assert_eq!(d["name"], "Renombrado");
        assert_eq!(d["queries"][0]["m"], local["queries"][0]["m"]);
        assert_eq!(d["queries"][1]["name"], "Otra");
        assert_eq!(d["load"], local["load"]);
    }
}
