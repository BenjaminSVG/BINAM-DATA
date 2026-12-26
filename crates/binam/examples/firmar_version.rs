use base64::{engine::general_purpose::STANDARD, Engine as _};
use binam::version_nueva::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

fn fuera_del_repositorio(ruta: &Path) -> Result<(), Box<dyn Error>> {
    let padre = ruta
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let destino = padre.canonicalize()?;
    let real = if ruta.exists() {
        ruta.canonicalize()?
    } else {
        destino.join(ruta.file_name().ok_or("Ruta inválida.")?)
    };
    for ancestro in real.ancestors() {
        if ancestro.join(".git").exists() {
            return Err("La clave privada debe estar fuera del repositorio.".into());
        }
    }
    let normalizada = real
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    if normalizada
        .split('\\')
        .any(|parte| parte.starts_with("onedrive"))
        || normalizada.contains("d:\\obi-build\\")
    {
        return Err("La clave privada debe estar fuera de OneDrive y D:\\obi-build.".into());
    }
    Ok(())
}

fn crear(ruta: &Path, contenido: &[u8]) -> io::Result<()> {
    let mut archivo = OpenOptions::new().write(true).create_new(true).open(ruta)?;
    archivo.write_all(contenido)?;
    archivo.sync_all()
}

fn publica(clave: &Ed25519KeyPair) -> [u8; 32] {
    clave.public_key().as_ref().try_into().expect("Ed25519")
}

fn ejecutar(args: &[String]) -> Result<(), Box<dyn Error>> {
    match args {
        [orden, privada] if orden == "generar" => {
            let ruta = Path::new(privada);
            fuera_del_repositorio(ruta)?;
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "No se pudo generar la clave.")?;
            crear(ruta, pkcs8.as_ref())?;
            let clave = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "Clave inválida.")?;
            println!("Clave pública en base64: {}", STANDARD.encode(publica(&clave)));
            println!("Clave pública para Rust: {:?}", publica(&clave));
        }
        [orden, privada, numero, instalador, notas, salida] if orden == "firmar" => {
            let ruta = Path::new(privada);
            fuera_del_repositorio(ruta)?;
            let clave = Ed25519KeyPair::from_pkcs8(&fs::read(ruta)?).map_err(|_| "Clave privada inválida.")?;
            let mut setup = Vec::new();
            File::open(instalador)?.take(MAX_SETUP + 1).read_to_end(&mut setup)?;
            if !setup_declara_version(&setup, numero) {
                return Err("El instalador no declara la versión que vas a firmar.".into());
            }
            let contenido = serde_json::to_vec(&Manifiesto {
                esquema: 1,
                producto: "binam-data".into(),
                version: numero.clone(),
                setup: medir_setup(&setup[..])?,
                notas: notas.clone(),
            })?;
            let sobre = serde_json::to_vec(&Sobre {
                contenido: STANDARD.encode(&contenido),
                firma: STANDARD.encode(clave.sign(&mensaje(&contenido)).as_ref()),
            })?;
            verificar(&sobre, &[publica(&clave)], "0.0.0")?.ok_or("La versión debe ser mayor que 0.0.0.")?;
            crear(Path::new(salida), &sobre)?;
        }
        [orden, clave, sobre, instalador] if orden == "comprobar" => {
            let clave: [u8; 32] = STANDARD.decode(clave)?.try_into().map_err(|_| "Clave pública inválida.")?;
            let mut bytes = Vec::new();
            File::open(sobre)?.take((MAX_SOBRE + 1) as u64).read_to_end(&mut bytes)?;
            let manifiesto = verificar(&bytes, &[clave], "0.0.0")?.ok_or("Versión no válida.")?;
            let mut setup = Vec::new();
            File::open(instalador)?.take(MAX_SETUP + 1).read_to_end(&mut setup)?;
            verificar_setup(&setup[..], &manifiesto.setup)?;
            if !setup_declara_version(&setup, &manifiesto.version) {
                return Err("El instalador declara otra versión.".into());
            }
            println!("Firma e instalador verificados para la versión {}.", manifiesto.version);
        }
        _ => return Err("Uso: generar <privada> | firmar <privada> <versión> <instalador> <notas> <salida> | comprobar <pública-base64> <manifiesto> <instalador>".into()),
    }
    Ok(())
}

fn main() {
    if let Err(error) = ejecutar(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
