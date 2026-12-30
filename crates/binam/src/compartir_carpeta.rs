//! Informe compartido en una carpeta que sincroniza otro programa (OneDrive, Drive, Dropbox o red local). Sin interfaz.
//!
//! En la carpeta solo hay archivos que nunca cambian:
//! - `objetos/<resumen>.json`: un objeto de `compartir::separar`, con el SHA-256 de su contenido por nombre;
//! - `versiones/<resumen>.json`: una publicación (autor, fecha, comentario, versiones anteriores y sus objetos).
//!
//! Por eso dos personas nunca escriben el mismo archivo: publicar a la vez deja dos versiones «punta» que `traer` une.
//! La identidad de una versión es el resumen de su contenido, así que las copias en conflicto del sincronizador no
//! duplican nada, y un archivo a medio llegar no coincide con su resumen y se espera.

use crate::compartir::{self, Clave, Conflicto, Lado};
use crate::compartir_cifrado::{self as cifrado, Cifrado};
use std::sync::Arc;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MARCADOR: &str = "proteccion-v1";
const OBJETOS_CIFRADOS: &str = "objetos-cifrados";
const VERSIONES_CIFRADAS: &str = "versiones-cifradas";
const MARCADOR_BYTES: u64 = cifrado::SAL as u64 + cifrado::EXTRA;
pub(crate) const CONTRASENA: &str = "Escribe la contraseña de la carpeta compartida.";
const MEZCLA: &str = "La carpeta mezcla archivos protegidos y sin protección.";
const VERSIONES: &str = "versiones";
const OBJETOS: &str = "objetos";
const MAX_VERSION: u64 = 8 << 20;
const MAX_VERSIONES: usize = 10_000;
const MAX_FICHAS_BYTES: u64 = 64 << 20;
const MAX_LECTURA_OBJETOS: u64 = 1 << 30;
const MAX_ENTRADAS: usize = 100_000;
const MAX_AUTOR: usize = 80;
const MAX_COMENTARIO: usize = 2_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ficha {
    autor: String,
    /// segundos desde 1970 (UTC)
    cuando: u64,
    comentario: String,
    padres: Vec<String>,
    /// ruta de `compartir::separar` → resumen del contenido
    objetos: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Version {
    pub id: String,
    pub autor: String,
    pub cuando: u64,
    pub comentario: String,
    pub padres: Vec<String>,
    /// `false`: aún falta algo por sincronizar (o se perdió); no se puede abrir
    pub completa: bool,
}

#[derive(Debug)]
pub enum Fallo {
    /// hay versiones que no he traído: `traer` antes de publicar
    HayCambios,
    /// el mismo objeto cambió en dos sitios: elegir y repetir `traer`
    Conflictos(Vec<Conflicto>),
    Error(String),
}

impl From<String> for Fallo {
    fn from(e: String) -> Self {
        Fallo::Error(e)
    }
}

#[derive(Debug)]
pub struct Publicado {
    /// lo que hay que guardar como `visto` para la próxima vez
    pub visto: Vec<String>,
    /// campos que `compartir::depurar` no dejó salir
    pub quitado: Vec<String>,
}

#[derive(Debug)]
pub struct Traido {
    /// mi informe con los cambios de los demás y mis credenciales y rutas intactas
    pub documento: Json,
    pub visto: Vec<String>,
    /// versiones que aún no se pueden leer
    pub pendientes: usize,
}

fn resumen(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn es_resumen(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(windows)]
fn fijar(ruta: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(ruta)
}

fn sin_enlaces(ruta: &Path) -> bool {
    let tramos: Vec<_> = ruta.ancestors().collect();
    tramos.iter().rev().all(|p| !fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()))
}

/// Contenido de un archivo normal (ni enlace ni carpeta) de como mucho `max` bytes.
fn leer(ruta: &Path, max: u64, restante: &mut u64) -> Result<Option<Vec<u8>>, String> {
    #[cfg(windows)]
    let Ok(_fijado) = fijar(ruta) else { return Ok(None) };
    let Ok(meta) = fs::symlink_metadata(ruta) else { return Ok(None) };
    if !meta.file_type().is_file() || meta.len() > max {
        return Ok(None);
    }
    let limite = max.min(*restante);
    if meta.len() > limite {
        return Err("Se superó el límite de lectura de la carpeta compartida.".into());
    }
    let Ok(archivo) = fs::File::open(ruta) else { return Ok(None) };
    let mut out = Vec::new();
    let lectura = archivo.take(limite + 1).read_to_end(&mut out);
    let leidos = out.len() as u64;
    *restante = restante.checked_sub(leidos).ok_or("Se superó el límite de lectura de la carpeta compartida.")?;
    Ok((lectura.is_ok() && leidos <= max).then_some(out))
}

struct Lectura {
    bytes: u64,
    entradas: usize,
    copias: Option<HashMap<String, Vec<PathBuf>>>,
}

impl Lectura {
    fn entrada(&mut self) -> Result<(), String> {
        self.entradas = self.entradas.checked_sub(1).ok_or("Demasiadas entradas en la carpeta compartida.")?;
        Ok(())
    }
}

/// Archivo temporal y renombrado: quien lea ve el archivo entero o no lo ve.
fn escribir_atomico(destino: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut azar = [0; 8];
    getrandom::getrandom(&mut azar).map_err(|_| "No se pudo generar un nombre temporal.")?;
    let temporal = destino.with_extension(format!("{:016x}.tmp", u64::from_ne_bytes(azar)));
    let error = |e: std::io::Error| format!("No se pudo escribir en la carpeta compartida: {e}");
    let mut f = fs::File::create_new(&temporal).map_err(error)?;
    let escrito = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    let hecho = escrito.and_then(|()| fs::rename(&temporal, destino));
    if let Err(e) = hecho {
        let _ = fs::remove_file(&temporal);
        return Err(error(e));
    }
    Ok(())
}

/// Versiones leídas de la carpeta.
struct Grafo {
    fichas: BTreeMap<String, Ficha>,
    completas: BTreeSet<String>,
    /// archivos que no se pueden leer todavía y versiones incompletas
    pendientes: usize,
    lectura: Lectura,
}

impl Grafo {
    /// Las versiones dadas y todas sus anteriores.
    fn linaje<'a>(&self, de: impl IntoIterator<Item = &'a String>) -> BTreeSet<String> {
        let mut vistas = BTreeSet::new();
        let mut falta: Vec<String> = de.into_iter().cloned().collect();
        while let Some(id) = falta.pop() {
            if let Some(f) = self.fichas.get(&id) {
                if vistas.insert(id) {
                    falta.extend(f.padres.iter().cloned());
                }
            }
        }
        vistas
    }

    /// Las que no son anteriores de otra del mismo conjunto, de más antigua a más nueva.
    fn puntas(&self, de: &BTreeSet<String>) -> Vec<String> {
        let tapadas = self.linaje(de.iter().filter_map(|id| self.fichas.get(id)).flat_map(|f| &f.padres));
        let mut out: Vec<String> = de.difference(&tapadas).cloned().collect();
        out.sort_by_key(|id| (self.fichas.get(id).map_or(0, |f| f.cuando), id.clone()));
        out
    }
}

#[derive(Clone)]
pub(crate) struct Proteccion {
    marcador: Vec<u8>,
    cifrado: Arc<Cifrado>,
}

pub struct Carpeta {
    raiz: Directorio,
    proteccion: Option<Proteccion>,
}

struct Directorio {
    ruta: PathBuf,
    #[cfg(windows)]
    _fijado: fs::File,
}

impl Directorio {
    fn abrir(ruta: PathBuf) -> std::io::Result<Self> {
        #[cfg(windows)]
        let _fijado = fijar(&ruta)?;
        if !fs::symlink_metadata(&ruta)?.file_type().is_dir() {
            return Err(std::io::Error::other("La ruta no es una carpeta normal."));
        }
        Ok(Self { ruta, #[cfg(windows)] _fijado })
    }
}

impl std::ops::Deref for Directorio {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.ruta
    }
}

impl AsRef<Path> for Directorio {
    fn as_ref(&self) -> &Path {
        self
    }
}

impl Carpeta {
    /// `raiz`: la carpeta que eligió el usuario; debe existir.
    pub fn abrir(raiz: &Path) -> Result<Self, String> {
        Self::abrir_protegida(raiz, None, None)
    }

    fn directorio(raiz: &Path) -> Result<Directorio, String> {
        if !sin_enlaces(raiz) {
            return Err("La ruta de la carpeta compartida contiene un enlace o una unión.".into());
        }
        let dir = Directorio::abrir(raiz.to_path_buf()).map_err(|e| format!("No se puede abrir la carpeta compartida: {e}"))?;
        if !sin_enlaces(raiz) {
            return Err("La ruta de la carpeta compartida contiene un enlace o una unión.".into());
        }
        Ok(dir)
    }

    fn marcador(raiz: &Path) -> Result<Option<Vec<u8>>, String> {
        let ruta = raiz.join(MARCADOR);
        match fs::symlink_metadata(&ruta) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(cifrado::ERROR.into()),
            Ok(_) => {}
        }
        let mut restante = MARCADOR_BYTES;
        leer(&ruta, MARCADOR_BYTES, &mut restante)?
            .filter(|b| b.len() as u64 == MARCADOR_BYTES)
            .map(Some).ok_or_else(|| cifrado::ERROR.into())
    }

    pub(crate) fn abrir_protegida(raiz: &Path, password: Option<&str>, sesion: Option<&Proteccion>) -> Result<Self, String> {
        let raiz = Self::directorio(raiz)?;
        let proteccion = match Self::marcador(&raiz)? {
            Some(marcador) => Some(match sesion {
                Some(p) if p.marcador == marcador => p.clone(),
                _ => {
                    let cifrado = Cifrado::abrir(&marcador, password.ok_or(CONTRASENA)?)?;
                    Proteccion { marcador, cifrado: Arc::new(cifrado) }
                }
            }),
            None if sesion.is_some() => return Err(cifrado::ERROR.into()),
            None => None,
        };
        let carpeta = Self { raiz, proteccion };
        carpeta.verificar_modo()?;
        Ok(carpeta)
    }

    pub(crate) fn crear_protegida(raiz: &Path, password: &str) -> Result<Self, String> {
        let raiz = Self::directorio(raiz)?;
        let no_vacia = "Para proteger una carpeta compartida, elige una carpeta vacía.";
        if fs::read_dir(&raiz).map_err(|_| no_vacia)?.next().is_some() {
            return Err(no_vacia.into());
        }
        let (cifrado, marcador) = Cifrado::crear(password)?;
        let mut archivo = fs::File::create_new(raiz.join(MARCADOR)).map_err(|_| no_vacia)?;
        if archivo.write_all(&marcador).and_then(|()| archivo.sync_all()).is_err() {
            // un marcador a medias dejaría la carpeta sin abrir y sin poder protegerla de nuevo
            drop(archivo);
            let _ = fs::remove_file(raiz.join(MARCADOR));
            return Err(cifrado::ERROR.into());
        }
        let carpeta = Self { raiz, proteccion: Some(Proteccion { marcador, cifrado: Arc::new(cifrado) }) };
        carpeta.sub(OBJETOS, true)?;
        carpeta.sub(VERSIONES, true)?;
        Ok(carpeta)
    }

    pub(crate) fn proteccion(&self) -> Option<Proteccion> {
        self.proteccion.clone()
    }

    fn verificar_modo(&self) -> Result<(), String> {
        if Self::marcador(&self.raiz)?.as_deref() != self.proteccion.as_ref().map(|p| p.marcador.as_slice()) {
            return Err(cifrado::ERROR.into());
        }
        let prohibidos = if self.proteccion.is_some() { [OBJETOS, VERSIONES] } else { [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] };
        for nombre in prohibidos {
            match fs::symlink_metadata(self.raiz.join(nombre)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(MEZCLA.into()),
            }
        }
        Ok(())
    }

    fn id(&self, bytes: &[u8]) -> String {
        match &self.proteccion {
            Some(p) => p.cifrado.id(bytes),
            None => resumen(bytes),
        }
    }

    fn leer_dato(&self, ruta: &Path, clase: &str, max: u64, restante: &mut u64) -> Result<Option<Vec<u8>>, String> {
        let Some(p) = &self.proteccion else { return leer(ruta, max, restante) };
        let bytes = match leer(ruta, max + cifrado::EXTRA, restante)? {
            Some(bytes) => bytes,
            None if fs::symlink_metadata(ruta).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) => return Ok(None),
            None => return Err(cifrado::ERROR.into()),
        };
        let id = ruta.file_name().and_then(|n| n.to_str()).and_then(|n| n.get(..64))
            .filter(|id| es_resumen(id)).ok_or(cifrado::ERROR)?;
        let abierto = p.cifrado.descifrar(clase.as_bytes(), id.as_bytes(), bytes)?;
        if self.id(&abierto) != id {
            return Err(cifrado::ERROR.into());
        }
        Ok(Some(abierto))
    }

    fn escribir_dato(&self, dir: &Path, clase: &str, id: &str, bytes: &[u8]) -> Result<(), String> {
        self.verificar_modo()?;
        let destino = dir.join(format!("{id}.json"));
        match &self.proteccion {
            Some(p) => escribir_atomico(&destino, &p.cifrado.sellar(clase.as_bytes(), id.as_bytes(), bytes)?),
            None => escribir_atomico(&destino, bytes),
        }
    }

    /// Subcarpeta real (nunca un enlace o unión que lleve fuera).
    fn sub(&self, nombre: &str, crear: bool) -> Result<Option<Directorio>, String> {
        self.verificar_modo()?;
        let nombre = match (self.proteccion.is_some(), nombre) {
            (true, OBJETOS) => OBJETOS_CIFRADOS,
            (true, VERSIONES) => VERSIONES_CIFRADAS,
            _ => nombre,
        };
        let ruta = self.raiz.join(nombre);
        if crear {
            // si ya existe, se comprueba abajo qué es
            let _ = fs::create_dir(&ruta);
        }
        match Directorio::abrir(ruta) {
            Ok(dir) => Ok(Some(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !crear => Ok(None),
            Err(e) => Err(format!("No se puede usar la carpeta compartida: {e}")),
        }
    }

    /// El objeto con ese resumen; si el sincronizador dejó mal el original, busca entre sus copias.
    fn objeto(&self, dir: &Path, hash: &str, lectura: &mut Lectura) -> Result<Option<Vec<u8>>, String> {
        let bueno = |ruta: PathBuf, bytes: &mut u64| {
            Ok::<_, String>(self.leer_dato(&ruta, OBJETOS, compartir::MAX_ARCHIVO as u64, bytes)?.filter(|b| self.id(b) == hash))
        };
        if let Some(b) = bueno(dir.join(format!("{hash}.json")), &mut lectura.bytes)? {
            return Ok(Some(b));
        }
        if lectura.copias.is_none() {
            let mut indice: HashMap<String, Vec<PathBuf>> = HashMap::new();
            if let Ok(entradas) = fs::read_dir(dir) {
                for e in entradas {
                    lectura.entrada()?;
                    let Ok(e) = e else { continue };
                    let nombre = e.file_name();
                    if let Some(n) = nombre.to_str().filter(|n| n.len() > 69 && n.ends_with(".json")) {
                        if let Some(h) = n.get(..64).filter(|h| es_resumen(h)) {
                            indice.entry(h.to_string()).or_default().push(e.path());
                        }
                    }
                }
            }
            lectura.copias = Some(indice);
        }
        for copia in lectura.copias.as_ref().and_then(|i| i.get(hash)).into_iter().flatten() {
            if let Some(b) = bueno(copia.clone(), &mut lectura.bytes)? {
                return Ok(Some(b));
            }
        }
        Ok(None)
    }

    fn grafo(&self) -> Result<Grafo, String> {
        let mut g = Grafo {
            fichas: BTreeMap::new(), completas: BTreeSet::new(), pendientes: 0,
            lectura: Lectura { bytes: MAX_LECTURA_OBJETOS, entradas: MAX_ENTRADAS, copias: None },
        };
        let objetos = self.sub(OBJETOS, false)?;
        let protegidos = match (self.proteccion.is_some(), objetos.as_deref()) {
            (true, Some(dir)) => {
                let mut ids = BTreeSet::new();
                for e in fs::read_dir(dir).map_err(|_| cifrado::ERROR)? {
                    g.lectura.entrada()?;
                    let e = e.map_err(|_| cifrado::ERROR)?;
                    if e.path().extension().is_some_and(|ext| ext == "tmp") {
                        continue;
                    }
                    let bytes = self.leer_dato(&e.path(), OBJETOS, compartir::MAX_ARCHIVO as u64, &mut g.lectura.bytes)?
                        .ok_or(cifrado::ERROR)?;
                    ids.insert(self.id(&bytes));
                }
                Some(ids)
            }
            _ => None,
        };
        let Some(dir) = self.sub(VERSIONES, false)? else { return Ok(g) };
        let entradas = fs::read_dir(&dir).map_err(|e| format!("No se puede leer la carpeta compartida: {e}"))?;
        let mut restante = MAX_FICHAS_BYTES;
        for e in entradas {
            g.lectura.entrada()?;
            let Ok(e) = e else { continue };
            if !e.file_name().to_str().is_some_and(|n| n.ends_with(".json")) {
                if self.proteccion.is_some() && !e.path().extension().is_some_and(|ext| ext == "tmp") {
                    return Err(cifrado::ERROR.into());
                }
                continue;
            }
            let ficha = self.leer_dato(&e.path(), VERSIONES, MAX_VERSION, &mut restante)?.and_then(|b| {
                let f: Ficha = serde_json::from_slice(&b).ok()?;
                let valida = f.autor.chars().count() <= MAX_AUTOR
                    && f.comentario.chars().count() <= MAX_COMENTARIO
                    && f.padres.len() <= MAX_VERSIONES
                    && f.objetos.len() <= compartir::MAX_ARCHIVOS
                    && f.padres.iter().chain(f.objetos.values()).all(|h| es_resumen(h));
                valida.then(|| (self.id(&b), f))
            });
            match ficha {
                Some((id, f)) => {
                    g.fichas.insert(id, f);
                }
                None if self.proteccion.is_some() => return Err(cifrado::ERROR.into()),
                None => g.pendientes += 1,
            }
            if g.fichas.len() > MAX_VERSIONES {
                return Err(format!("La carpeta compartida tiene más de {MAX_VERSIONES} versiones."));
            }
        }
        let mut hijos: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut incompletos = BTreeSet::new();
        let mut falta = Vec::new();
        for (id, f) in &g.fichas {
            for p in &f.padres {
                hijos.entry(p).or_default().push(id);
                if !g.fichas.contains_key(p) {
                    falta.push(id.as_str());
                }
            }
        }
        while let Some(id) = falta.pop() {
            if incompletos.insert(id) {
                falta.extend(hijos.get(id).into_iter().flatten().copied());
            }
        }
        let mut presentes: HashMap<&str, bool> = HashMap::new();
        for (id, f) in &g.fichas {
            let mut enteros = !incompletos.contains(id.as_str());
            for h in f.objetos.values() {
                if !enteros {
                    break;
                }
                let presente = match presentes.entry(h.as_str()) {
                    std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        *e.insert(match (&protegidos, objetos.as_deref()) {
                            (Some(ids), _) => ids.contains(h),
                            (None, Some(d)) => self.objeto(d, h, &mut g.lectura)?.is_some(),
                            _ => false,
                        })
                    }
                };
                if !presente {
                    enteros = false;
                    break;
                }
            }
            if enteros {
                g.completas.insert(id.clone());
            } else {
                g.pendientes += 1;
            }
        }
        Ok(g)
    }

    fn documento(&self, g: &mut Grafo, id: &str) -> Result<Json, String> {
        let falta = || "Esa versión aún no ha terminado de sincronizarse.".to_string();
        let ficha = g.fichas.get(id).ok_or_else(falta)?;
        let dir = self.sub(OBJETOS, false)?.ok_or_else(falta)?;
        if ficha.objetos.len() > compartir::MAX_ARCHIVOS {
            return Err("La versión tiene demasiados objetos.".into());
        }
        let mut archivos = BTreeMap::new();
        let mut total = 0;
        for (ruta, hash) in &ficha.objetos {
            let bytes = self.objeto(&dir, hash, &mut g.lectura)?.ok_or_else(falta)?;
            total += bytes.len();
            if total > compartir::MAX_TOTAL {
                return Err("La versión es demasiado grande.".into());
            }
            archivos.insert(ruta.clone(), bytes);
        }
        let mut documento = compartir::unir(&archivos)?;
        compartir::quitar_estado_visual(&mut documento);
        Ok(documento)
    }

    /// Versiones publicadas, de más nueva a más antigua, y cuántas cosas faltan por llegar.
    pub fn historial(&self) -> Result<(Vec<Version>, usize), String> {
        let g = self.grafo()?;
        let mut out: Vec<Version> = g.fichas.iter().map(|(id, f)| Version {
            id: id.clone(),
            autor: f.autor.clone(),
            cuando: f.cuando,
            comentario: f.comentario.clone(),
            padres: f.padres.clone(),
            completa: g.completas.contains(id),
        }).collect();
        out.sort_by(|a, b| (b.cuando, &b.id).cmp(&(a.cuando, &a.id)));
        Ok((out, g.pendientes))
    }

    /// El informe tal como quedó en una versión (ya depurado; usa `compartir::restaurar_local` si es el propio).
    pub fn recuperar(&self, id: &str) -> Result<Json, String> {
        self.documento(&mut self.grafo()?, id)
    }

    /// Publica mi informe. `visto` son las versiones que ya contiene (lo que devolvió la última operación).
    pub fn publicar(&self, documento: &Json, visto: &[String], autor: &str, comentario: &str) -> Result<Publicado, Fallo> {
        let limpio = |s: &str, max: usize| compartir::sin_perfil(s).chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect::<String>();
        let autor = limpio(autor.trim(), MAX_AUTOR);
        if autor.is_empty() {
            return Err(Fallo::Error("Escribe tu nombre para publicar.".into()));
        }
        let mut g = self.grafo()?;
        if g.completas.is_empty() && g.pendientes > 0 {
            return Err(Fallo::Error("La carpeta compartida aún se está sincronizando.".into()));
        }
        let puntas = g.puntas(&g.completas);
        let mios = g.linaje(visto);
        if puntas.iter().any(|p| !mios.contains(p)) {
            return Err(Fallo::HayCambios);
        }
        let padres = g.puntas(&mios);
        let (depurado, quitado) = compartir::depurar(documento);
        let archivos = compartir::separar(&depurado)?;
        let objetos: BTreeMap<String, String> = archivos.iter().map(|(r, b)| (r.clone(), self.id(b))).collect();
        if let [unico] = padres.as_slice() {
            if g.completas.contains(unico) && g.fichas[unico].objetos == objetos {
                return Ok(Publicado { visto: padres, quitado });
            }
        }
        let dir = self.sub(OBJETOS, true)?.ok_or_else(|| "No se pudo crear la carpeta de objetos.".to_string())?;
        for (ruta, bytes) in &archivos {
            let hash = &objetos[ruta];
            if self.objeto(&dir, hash, &mut g.lectura)?.is_none() {
                self.escribir_dato(&dir, OBJETOS, hash, bytes)?;
            }
        }
        // la ficha va la última: quien la vea ya puede tener sus objetos
        let cuando = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let ficha = Ficha { autor, cuando, comentario: limpio(comentario, MAX_COMENTARIO), padres, objetos };
        let bytes = serde_json::to_vec(&ficha).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_VERSION {
            return Err(Fallo::Error("El informe tiene demasiados objetos para publicarlo.".into()));
        }
        let id = self.id(&bytes);
        let dir = self.sub(VERSIONES, true)?.ok_or_else(|| "No se pudo crear la carpeta de versiones.".to_string())?;
        self.escribir_dato(&dir, VERSIONES, &id, &bytes)?;
        Ok(Publicado { visto: vec![id], quitado })
    }

    /// Une a mi informe lo publicado que no tiene. `mio = None`: me incorporo y parto de lo publicado.
    /// No escribe nada en la carpeta.
    pub fn traer(&self, mio: Option<&Json>, visto: &[String], elecciones: &BTreeMap<Clave, Lado>) -> Result<Traido, Fallo> {
        let mut g = self.grafo()?;
        let mut mios = g.linaje(visto);
        let mut incluido: BTreeSet<String> = visto.iter().cloned().collect();
        let mut actual = mio.map(|d| compartir::depurar(d).0);
        for punta in g.puntas(&g.completas) {
            if mios.contains(&punta) {
                continue;
            }
            let suyo = self.documento(&mut g, &punta)?;
            actual = Some(match actual {
                None => suyo,
                Some(propio) => {
                    let comunes: BTreeSet<String> = g.linaje([&punta]).intersection(&mios).cloned().collect();
                    // sin una única base segura se compara todo y se pregunta: nunca se pisa en silencio
                    let base = match g.puntas(&comunes).as_slice() {
                        [una] => self.documento(&mut g, una)?,
                        _ => Json::Null,
                    };
                    compartir::fusionar(&base, &propio, &suyo, elecciones).map_err(Fallo::Conflictos)?
                }
            });
            mios.extend(g.linaje([&punta]));
            incluido.insert(punta);
        }
        let Some(actual) = actual else {
            return Err(Fallo::Error("En la carpeta aún no hay ningún informe completo.".into()));
        };
        let documento = match mio {
            Some(local) => compartir::restaurar_local(&actual, local),
            None => actual,
        };
        let conocidas = g.puntas(&incluido.iter().filter(|v| g.fichas.contains_key(*v)).cloned().collect());
        // una versión de `visto` que aún no llegó a esta copia de la carpeta no se olvida
        let visto = conocidas.into_iter().chain(incluido.into_iter().filter(|v| !g.fichas.contains_key(v))).collect();
        Ok(Traido { documento, visto, pendientes: g.pendientes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Temporal(PathBuf);
    impl Temporal {
        fn new() -> Self {
            let mut azar = [0; 8];
            getrandom::getrandom(&mut azar).unwrap();
            let d = std::env::temp_dir().join(format!("binam-compartir-{:016x}", u64::from_ne_bytes(azar)));
            fs::create_dir(&d).unwrap();
            Temporal(d)
        }
    }
    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Dos equipos, cada uno con su copia de la carpeta.
    fn dos_copias() -> (Temporal, Temporal, Carpeta, Carpeta) {
        let (a, b) = (Temporal::new(), Temporal::new());
        let (ca, cb) = (Carpeta::abrir(&a.0).unwrap(), Carpeta::abrir(&b.0).unwrap());
        (a, b, ca, cb)
    }

    fn archivos(d: &Path, sub: &str) -> Vec<PathBuf> {
        fs::read_dir(d.join(sub)).into_iter().flatten().map(|e| e.unwrap().path()).collect()
    }

    /// El sincronizador: copia a cada lado lo que le falta.
    fn sincronizar(a: &Temporal, b: &Temporal) {
        for sub in [OBJETOS, VERSIONES] {
            for (de, hacia) in [(a, b), (b, a)] {
                for f in archivos(&de.0, sub) {
                    fs::create_dir_all(hacia.0.join(sub)).unwrap();
                    let destino = hacia.0.join(sub).join(f.file_name().unwrap());
                    if !destino.exists() {
                        fs::copy(&f, destino).unwrap();
                    }
                }
            }
        }
    }

    fn informe() -> Json {
        json!({
            "openbi": 1, "name": "Ventas", "tables": {},
            "measures": { "A": { "expression": "1" }, "B": { "expression": "1" } },
            "report": { "pages": [{ "id": "p1", "name": "Uno", "visuals": [] }] },
        })
    }

    const PASSWORD: &str = "frase de prueba 123";

    #[test]
    fn carpeta_protegida_cifra_todo_y_abre_en_otra_copia() {
        let origen = Temporal::new();
        let copia = Temporal::new();
        assert!(Carpeta::crear_protegida(&origen.0, "muy corta").is_err());
        assert!(fs::read_dir(&origen.0).unwrap().next().is_none());
        let carpeta = Carpeta::crear_protegida(&origen.0, PASSWORD).unwrap();
        let mut d = informe();
        d["name"] = json!("Nombre privado del informe");
        d["measures"]["Indicador confidencial"] = json!({ "expression": "12345654321" });
        let publicado = carpeta.publicar(&d, &[], "Autora privada", "Comentario confidencial").unwrap();
        assert!(matches!(Carpeta::abrir(&origen.0), Err(e) if e == CONTRASENA));
        assert!(matches!(Carpeta::abrir_protegida(&origen.0, Some("contraseña errónea"), None), Err(e) if e == cifrado::INCORRECTA));

        let secretos = [
            "Nombre privado del informe", "Indicador confidencial", "12345654321", "Autora privada",
            "Comentario confidencial", PASSWORD,
        ];
        let comprobar = |ruta: &Path| {
            let bytes = fs::read(ruta).unwrap();
            let texto = String::from_utf8_lossy(&bytes);
            for secreto in secretos {
                assert!(!texto.contains(secreto));
                assert!(!ruta.to_string_lossy().contains(secreto));
            }
        };
        let marcador = origen.0.join(MARCADOR);
        comprobar(&marcador);
        fs::copy(&marcador, copia.0.join(MARCADOR)).unwrap();
        for sub in [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] {
            fs::create_dir(copia.0.join(sub)).unwrap();
            for f in archivos(&origen.0, sub) {
                comprobar(&f);
                fs::copy(&f, copia.0.join(sub).join(f.file_name().unwrap())).unwrap();
            }
        }
        let abierta = Carpeta::abrir_protegida(&copia.0, Some(PASSWORD), None).unwrap();
        let t = abierta.traer(None, &[], &nada()).unwrap();
        assert_eq!(t.documento, d);
        assert_eq!(t.visto, publicado.visto);
        let (historial, _) = abierta.historial().unwrap();
        assert_eq!(historial[0].autor, "Autora privada");
        assert_eq!(historial[0].comentario, "Comentario confidencial");
        assert_eq!(abierta.recuperar(&t.visto[0]).unwrap(), d);
    }

    #[test]
    fn un_archivo_protegido_manipulado_impide_leer_y_publicar() {
        let t = Temporal::new();
        let carpeta = Carpeta::crear_protegida(&t.0, PASSWORD).unwrap();
        let publicado = carpeta.publicar(&informe(), &[], "Ana", "").unwrap();
        for sub in [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] {
            let ruta = archivos(&t.0, sub).pop().unwrap();
            let original = fs::read(&ruta).unwrap();
            let mut alterado = original.clone();
            alterado[12] ^= 1;
            fs::write(&ruta, &alterado).unwrap();
            assert_eq!(carpeta.historial().unwrap_err(), cifrado::ERROR);
            assert!(matches!(carpeta.publicar(&informe(), &publicado.visto, "Ana", ""), Err(Fallo::Error(e)) if e == cifrado::ERROR));
            assert_eq!(fs::read(&ruta).unwrap(), alterado);
            fs::write(&ruta, original).unwrap();
        }
        fs::create_dir(t.0.join(OBJETOS)).unwrap();
        assert_eq!(carpeta.historial().unwrap_err(), MEZCLA);
        fs::remove_dir(t.0.join(OBJETOS)).unwrap();
        fs::write(t.0.join(OBJETOS_CIFRADOS).join("en-claro.json"), "{}").unwrap();
        assert_eq!(carpeta.historial().unwrap_err(), cifrado::ERROR);
        fs::remove_file(t.0.join(MARCADOR)).unwrap();
        assert!(matches!(Carpeta::abrir(&t.0), Err(e) if e == MEZCLA));
    }

    /// Cada forma de estropear un archivo: un byte en el nonce, el cifrado y la etiqueta, cortarlo, vaciarlo y alargarlo.
    fn estropeados(original: &[u8]) -> Vec<(String, Vec<u8>)> {
        let n = original.len();
        let mut out: Vec<(String, Vec<u8>)> = [0, 11, 12, n / 2, n - 16, n - 1].into_iter().map(|i| {
            let mut b = original.to_vec();
            b[i] ^= 1;
            (format!("byte {i} de {n}"), b)
        }).collect();
        for corte in [0, 1, 11, 12, 27, n - 1] {
            out.push((format!("cortado a {corte}"), original[..corte].to_vec()));
        }
        out.push(("un byte añadido".into(), [original, &[0]].concat()));
        out.push(("duplicado".into(), [original, original].concat()));
        out
    }

    /// Carpeta protegida con una versión publicada.
    fn protegida(clave: &str) -> (Temporal, Carpeta, Vec<String>) {
        let t = Temporal::new();
        let carpeta = Carpeta::crear_protegida(&t.0, clave).unwrap();
        let visto = carpeta.publicar(&informe(), &[], "Ana", "").unwrap().visto;
        (t, carpeta, visto)
    }

    fn todo_falla(carpeta: &Carpeta, visto: &[String], que: &str) {
        assert_eq!(carpeta.historial().unwrap_err(), cifrado::ERROR, "{que}");
        assert_eq!(carpeta.recuperar(&visto[0]).unwrap_err(), cifrado::ERROR, "{que}");
        assert!(matches!(carpeta.traer(None, &[], &nada()), Err(Fallo::Error(e)) if e == cifrado::ERROR), "{que}");
        assert!(matches!(carpeta.publicar(&con(&informe(), "A", "9"), visto, "Ana", ""), Err(Fallo::Error(e)) if e == cifrado::ERROR), "{que}");
    }

    #[test]
    fn hostil_marcador_alterado_no_abre() {
        let (t, _, _) = protegida(PASSWORD);
        let ruta = t.0.join(MARCADOR);
        let original = fs::read(&ruta).unwrap();
        let abrir = || Carpeta::abrir_protegida(&t.0, Some(PASSWORD), None).err();
        // sal, nonce y etiqueta
        for i in [0, cifrado::SAL - 1, cifrado::SAL, original.len() - 1] {
            let mut b = original.clone();
            b[i] ^= 1;
            fs::write(&ruta, &b).unwrap();
            assert_eq!(abrir().unwrap(), cifrado::INCORRECTA, "byte {i}");
        }
        for b in [vec![], original[..cifrado::SAL].to_vec(), original[..original.len() - 1].to_vec(), [&original[..], &[0]].concat(), vec![0; 10 << 20]] {
            fs::write(&ruta, &b).unwrap();
            assert_eq!(abrir().unwrap(), cifrado::ERROR, "{} bytes", b.len());
        }
        fs::remove_file(&ruta).unwrap();
        fs::create_dir(&ruta).unwrap();
        assert_eq!(abrir().unwrap(), cifrado::ERROR);
    }

    #[test]
    fn hostil_archivos_alterados_no_entregan_nada() {
        let (t, carpeta, visto) = protegida(PASSWORD);
        for sub in [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] {
            let ruta = archivos(&t.0, sub).pop().unwrap();
            let original = fs::read(&ruta).unwrap();
            for (que, b) in estropeados(&original) {
                fs::write(&ruta, b).unwrap();
                todo_falla(&carpeta, &visto, &format!("{sub}: {que}"));
            }
            fs::write(&ruta, original).unwrap();
        }
        assert_eq!(carpeta.recuperar(&visto[0]).unwrap(), informe(), "restaurados, se lee otra vez");
    }

    #[test]
    fn hostil_piezas_intercambiadas() {
        let (a, ca, va) = protegida(PASSWORD);
        let (b, _cb, _) = protegida(PASSWORD);
        let sal = |t: &Temporal| fs::read(t.0.join(MARCADOR)).unwrap()[..cifrado::SAL].to_vec();
        assert_ne!(sal(&a), sal(&b), "cada carpeta tiene su sal, también con la misma contraseña");
        // dos archivos de la misma carpeta, con el nombre cambiado
        let objetos = archivos(&a.0, OBJETOS_CIFRADOS);
        let (x, y) = (fs::read(&objetos[0]).unwrap(), fs::read(&objetos[1]).unwrap());
        fs::write(&objetos[0], &y).unwrap();
        fs::write(&objetos[1], &x).unwrap();
        todo_falla(&ca, &va, "objetos intercambiados");
        fs::write(&objetos[0], x).unwrap();
        fs::write(&objetos[1], y).unwrap();
        // una ficha y un objeto de otra carpeta
        for sub in [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] {
            let ajeno = archivos(&b.0, sub).pop().unwrap();
            let destino = a.0.join(sub).join(ajeno.file_name().unwrap());
            fs::copy(&ajeno, &destino).unwrap();
            todo_falla(&ca, &va, "de otra carpeta");
            fs::remove_file(destino).unwrap();
        }
        // el marcador de otra carpeta: abre con su contraseña, pero no lee nada de esta
        fs::copy(b.0.join(MARCADOR), a.0.join(MARCADOR)).unwrap();
        todo_falla(&Carpeta::abrir_protegida(&a.0, Some(PASSWORD), None).unwrap(), &va, "marcador ajeno");
    }

    #[test]
    fn hostil_guardado_interrumpido_no_pisa_ni_deja_temporales() {
        let (t, carpeta, visto) = protegida(PASSWORD);
        let dir = t.0.join(VERSIONES_CIFRADAS);
        let antes: Vec<_> = archivos(&t.0, VERSIONES_CIFRADAS).iter().map(|r| fs::read(r).unwrap()).collect();
        // el renombrado final falla: el destino es una carpeta
        let destino = dir.join("ocupado.json");
        fs::create_dir(&destino).unwrap();
        assert!(escribir_atomico(&destino, b"nuevo").is_err());
        fs::remove_dir(&destino).unwrap();
        assert_eq!(archivos(&t.0, VERSIONES_CIFRADAS).iter().map(|r| fs::read(r).unwrap()).collect::<Vec<_>>(), antes);
        // restos de un corte de luz (un temporal a medias): se ignoran
        for sub in [OBJETOS_CIFRADOS, VERSIONES_CIFRADAS] {
            fs::write(t.0.join(sub).join("resto.0123456789abcdef.tmp"), b"a medias").unwrap();
        }
        assert_eq!(carpeta.recuperar(&visto[0]).unwrap(), informe());
    }

    #[test]
    fn hostil_el_mismo_contenido_se_cifra_distinto() {
        let (t, _, _) = protegida(PASSWORD);
        let marcador = fs::read(t.0.join(MARCADOR)).unwrap();
        let cifrado = Cifrado::abrir(&marcador, PASSWORD).unwrap();
        let (a, b) = (cifrado.sellar(b"clase", b"id", b"igual").unwrap(), cifrado.sellar(b"clase", b"id", b"igual").unwrap());
        assert_ne!(a[..12], b[..12], "nonce nuevo en cada escritura");
        assert!(cifrado.descifrar(b"otra", b"id", a.clone()).is_err());
        assert!(cifrado.descifrar(b"clase", b"otro", a.clone()).is_err());
        assert_eq!(cifrado.descifrar(b"clase", b"id", a).unwrap(), b"igual");
    }

    #[test]
    fn lectura_acumula_limite_de_archivos_y_entradas() {
        let t = Temporal::new();
        let ruta = t.0.join("objeto.json");
        fs::write(&ruta, b"abc").unwrap();
        let mut restante = 5;
        assert_eq!(leer(&ruta, 10, &mut restante).unwrap().unwrap(), b"abc".to_vec());
        assert!(leer(&ruta, 10, &mut restante).is_err());
        let mut lectura = Lectura { bytes: 0, entradas: 1, copias: None };
        assert!(lectura.entrada().is_ok());
        assert!(lectura.entrada().is_err());
    }

    #[test]
    fn abrir_y_recuperar_descartan_estado_de_ejecucion_visual() {
        let (_a, _b, ca, _cb) = dos_copias();
        let mut d = informe();
        d["report"]["pages"][0]["visuals"] = json!([
            {"id": "v1", "type": "pyvis", "script": "print(1)", "_sv": {"trusted": true}, "_svNew": true}
        ]);
        let publicado = ca.publicar(&d, &[], "Ana", "").unwrap();
        let esperado = json!({"id": "v1", "type": "pyvis", "script": "print(1)"});
        assert_eq!(ca.recuperar(&publicado.visto[0]).unwrap()["report"]["pages"][0]["visuals"][0], esperado);
        assert_eq!(ca.traer(None, &[], &nada()).unwrap().documento["report"]["pages"][0]["visuals"][0], esperado);
    }

    fn con(d: &Json, medida: &str, expr: &str) -> Json {
        let mut d = d.clone();
        d["measures"][medida] = json!({ "expression": expr });
        d
    }

    fn nada() -> BTreeMap<Clave, Lado> {
        BTreeMap::new()
    }

    /// Ana publica y Beto se incorpora: estado común de casi todas las pruebas.
    fn empezar() -> (Temporal, Temporal, Carpeta, Carpeta, Vec<String>) {
        let (a, b, ca, cb) = dos_copias();
        let v = ca.publicar(&informe(), &[], "Ana", "primera").unwrap().visto;
        sincronizar(&a, &b);
        let t = cb.traer(None, &[], &nada()).unwrap();
        assert_eq!((t.documento, &t.visto), (informe(), &v));
        (a, b, ca, cb, v)
    }

    #[test]
    fn publicar_y_traer() {
        let (a, b, ca, cb, v) = empezar();
        let beto = con(&informe(), "B", "2");
        let p = cb.publicar(&beto, &v, "Beto", "cambio B").unwrap();
        sincronizar(&a, &b);
        assert!(matches!(ca.publicar(&con(&informe(), "A", "2"), &v, "Ana", ""), Err(Fallo::HayCambios)));
        let t = ca.traer(Some(&con(&informe(), "A", "2")), &v, &nada()).unwrap();
        assert_eq!(t.documento["measures"], json!({ "A": { "expression": "2" }, "B": { "expression": "2" } }));
        assert_eq!(t.visto, p.visto);
        ca.publicar(&t.documento, &t.visto, "Ana", "cambio A").unwrap();
        let (historial, pendientes) = ca.historial().unwrap();
        assert_eq!((historial.len(), pendientes), (3, 0));
        assert_eq!(ca.recuperar(&v[0]).unwrap(), informe());
    }

    #[test]
    fn sin_cambios_no_crea_version() {
        let (_a, _b, ca, _cb, v) = empezar();
        assert_eq!(ca.publicar(&informe(), &v, "Ana", "nada").unwrap().visto, v);
        assert_eq!(ca.historial().unwrap().0.len(), 1);
    }

    #[test]
    fn publicar_a_la_vez_no_pierde_nada() {
        let (a, b, ca, cb, v) = empezar();
        let va = ca.publicar(&con(&informe(), "A", "ana"), &v, "Ana", "").unwrap().visto;
        cb.publicar(&con(&informe(), "B", "beto"), &v, "Beto", "").unwrap();
        sincronizar(&a, &b);
        let t = ca.traer(Some(&con(&informe(), "A", "ana")), &va, &nada()).unwrap();
        assert_eq!(t.documento["measures"]["A"]["expression"], "ana");
        assert_eq!(t.documento["measures"]["B"]["expression"], "beto");
        assert_eq!(t.visto.len(), 2);
        let unida = ca.publicar(&t.documento, &t.visto, "Ana", "unión").unwrap().visto;
        sincronizar(&a, &b);
        let t = cb.traer(Some(&con(&informe(), "B", "beto")), &cb.historial_de("Beto"), &nada()).unwrap();
        assert_eq!(t.visto, unida);
        assert_eq!(t.documento["measures"]["A"]["expression"], "ana");
    }

    impl Carpeta {
        fn historial_de(&self, autor: &str) -> Vec<String> {
            self.historial().unwrap().0.into_iter().filter(|v| v.autor == autor).map(|v| v.id).collect()
        }
    }

    #[test]
    fn el_mismo_objeto_pregunta() {
        let (a, b, ca, cb, v) = empezar();
        ca.publicar(&con(&informe(), "A", "ana"), &v, "Ana", "").unwrap();
        sincronizar(&a, &b);
        let beto = con(&informe(), "A", "beto");
        let Err(Fallo::Conflictos(c)) = cb.traer(Some(&beto), &v, &nada()) else { panic!("debía preguntar") };
        assert_eq!(c[0].clave, ["measures", "A"]);
        let t = cb.traer(Some(&beto), &v, &[(c[0].clave.clone(), Lado::Mio)].into()).unwrap();
        assert_eq!(t.documento, beto);
        cb.publicar(&t.documento, &t.visto, "Beto", "me quedo con la mía").unwrap();
    }

    #[test]
    fn a_medio_sincronizar() {
        let (a, b, ca, cb, v) = empezar();
        ca.publicar(&con(&informe(), "A", "2"), &v, "Ana", "").unwrap();
        // llegan la ficha nueva y un trozo de otra, pero no los objetos nuevos
        for f in archivos(&a.0, VERSIONES) {
            fs::copy(&f, b.0.join(VERSIONES).join(f.file_name().unwrap())).unwrap();
        }
        fs::write(b.0.join(VERSIONES).join("trozo.json"), b"{\"autor\":\"A").unwrap();
        fs::write(b.0.join(VERSIONES).join("otro.tmp"), b"x").unwrap();
        let t = cb.traer(Some(&informe()), &v, &nada()).unwrap();
        assert_eq!((t.documento, t.pendientes), (informe(), 2));
        assert_eq!(cb.historial().unwrap().0.iter().filter(|x| !x.completa).count(), 1);
        // un objeto cortado tampoco vale; al completarse, sí
        for f in archivos(&a.0, OBJETOS) {
            let destino = b.0.join(OBJETOS).join(f.file_name().unwrap());
            if !destino.exists() {
                fs::write(destino, &fs::read(&f).unwrap()[..3]).unwrap();
            }
        }
        assert_eq!(cb.traer(Some(&informe()), &v, &nada()).unwrap().documento, informe());
        for f in archivos(&a.0, OBJETOS) {
            fs::copy(&f, b.0.join(OBJETOS).join(f.file_name().unwrap())).unwrap();
        }
        assert_eq!(cb.traer(Some(&informe()), &v, &nada()).unwrap().documento, con(&informe(), "A", "2"));
    }

    #[test]
    fn carpeta_recien_compartida_sin_objetos_no_deja_publicar() {
        let (a, b, ca, cb) = dos_copias();
        ca.publicar(&informe(), &[], "Ana", "").unwrap();
        fs::create_dir(b.0.join(VERSIONES)).unwrap();
        for f in archivos(&a.0, VERSIONES) {
            fs::copy(&f, b.0.join(VERSIONES).join(f.file_name().unwrap())).unwrap();
        }
        assert!(matches!(cb.publicar(&informe(), &[], "Beto", ""), Err(Fallo::Error(_))));
    }

    #[test]
    fn copias_en_conflicto_del_sincronizador() {
        let (a, _b, ca, _cb, v) = empezar();
        let renombrar = |sub: &str, mover: bool| {
            for f in archivos(&a.0, sub) {
                let copia = f.with_file_name(format!("{} (copia en conflicto de PC).json", f.file_stem().unwrap().to_str().unwrap()));
                fs::copy(&f, copia).unwrap();
                if mover {
                    fs::remove_file(&f).unwrap();
                }
            }
        };
        renombrar(VERSIONES, false);
        renombrar(OBJETOS, true);
        let (historial, pendientes) = ca.historial().unwrap();
        assert_eq!((historial.len(), pendientes), (1, 0));
        assert_eq!(ca.recuperar(&v[0]).unwrap(), informe());
    }

    #[test]
    fn la_ficha_solo_lleva_lo_previsto() {
        let (a, _b, ca, _cb) = dos_copias();
        let mut d = informe();
        d["queries"] = json!([{ "name": "q", "m": r#"File.Contents("C:\Users\ana\v.csv")"# }]);
        let p = ca.publicar(&d, &[], "Equipo de ventas", r"ver C:\Users\ana\notas.txt").unwrap();
        assert!(!p.quitado.is_empty());
        let ficha: Json = serde_json::from_slice(&fs::read(&archivos(&a.0, VERSIONES)[0]).unwrap()).unwrap();
        assert_eq!(ficha.as_object().unwrap().keys().collect::<Vec<_>>(), ["autor", "comentario", "cuando", "objetos", "padres"]);
        assert_eq!(ficha["comentario"], r"ver RUTA_LOCAL\notas.txt");
        for sub in [VERSIONES, OBJETOS] {
            for f in archivos(&a.0, sub) {
                assert!(!fs::read_to_string(f).unwrap().contains(r"Users"));
            }
        }
        assert!(matches!(ca.publicar(&d, &p.visto, "  ", ""), Err(Fallo::Error(_))));
    }

    #[test]
    fn no_sigue_rutas_ni_enlaces() {
        let (a, _b, ca, _cb, v) = empezar();
        // una ficha que intenta leer fuera
        for (ruta, hash) in [("../../x.json", "0".repeat(64)), ("objetos/x.json", "../../secreto".to_string())] {
            let ficha = json!({ "autor": "x", "cuando": 1, "comentario": "", "padres": [], "objetos": { ruta: hash } });
            fs::write(a.0.join(VERSIONES).join("mala.json"), ficha.to_string()).unwrap();
            assert_eq!(ca.traer(Some(&informe()), &v, &nada()).unwrap().documento, informe());
        }
        fs::remove_dir_all(a.0.join(VERSIONES)).unwrap();
        let fuera = Temporal::new();
        // en Windows, una unión: no exige permisos, al contrario que un enlace simbólico
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(a.0.join(VERSIONES)).arg(&fuera.0).output().unwrap().status.success());
        #[cfg(unix)]
        std::os::unix::fs::symlink(&fuera.0, a.0.join(VERSIONES)).unwrap();
        assert!(Carpeta::abrir(&a.0.join(VERSIONES)).is_err());
        assert!(ca.historial().is_err());
        assert!(ca.publicar(&informe(), &[], "Ana", "").is_err());
        assert!(fs::read_dir(&fuera.0).unwrap().next().is_none());
        // quita solo el enlace, antes de que `Temporal` borre las carpetas
        #[cfg(windows)]
        fs::remove_dir(a.0.join(VERSIONES)).unwrap();
    }
}
