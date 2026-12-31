//! Protección opcional del proyecto `.binam` con contraseña.
//!
//! El archivo protegido es un sobre JSON (para que viaje por el mismo camino de texto que un `.binam` normal):
//! `{"binam":"cifrado-proyecto","v":1,"kdf":"argon2id","m":65536,"t":3,"p":1,"salt":"…","datos":"…"}`.
//! `datos` es `nonce || texto cifrado || etiqueta` (AES-256-GCM, clave de 256 bits de Argon2id) y la cabecera
//! entera va autenticada. La contraseña no se guarda: en memoria solo queda la clave derivada.

use crate::compartir_cifrado::{Cifrado, SAL};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zeroize::Zeroizing;

pub(crate) const MARCA: &str = "cifrado-proyecto";
/// Lo que ve quien intenta usar un proyecto protegido sin su contraseña (conversor, MCP, tareas, CLI).
pub const PROTEGIDO: &str = "El proyecto está protegido con contraseña: ábrelo en Binam Data y escribe la contraseña.";
pub(crate) const MAL: &str = "La contraseña es incorrecta o el archivo está dañado.";
pub(crate) const DANADO: &str = "El archivo protegido está dañado o usa un formato que esta versión no admite.";
pub(crate) const CORTA: &str = "La contraseña debe tener al menos 12 caracteres.";
pub(crate) const LARGA: &str = "La contraseña es demasiado larga.";
const MAX_PASSWORD: usize = 1024;

// Escritura: 64 MiB y 3 pasadas (unas décimas de segundo).
const M: u32 = 64 * 1024;
const T: u32 = 3;
const P: u32 = 1;
// Lectura: un archivo hostil no puede pedir más de 256 MiB ni más de 6 pasadas.
const M_LIMITES: std::ops::RangeInclusive<u32> = 19 * 1024..=256 * 1024;
const T_LIMITES: std::ops::RangeInclusive<u32> = 2..=6;
const P_LIMITES: std::ops::RangeInclusive<u32> = 1..=4;
const CLASE: &[u8] = b"binam-proyecto-v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sobre {
    binam: String,
    v: u32,
    kdf: String,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    datos: String,
}

fn cabecera(m: u32, t: u32, p: u32, salt: &str) -> Vec<u8> {
    format!("v=1;kdf=argon2id;m={m};t={t};p={p};salt={salt}").into_bytes()
}

/// ¿Es (o dice ser) un proyecto protegido? Se mira antes de intentar leerlo como proyecto normal.
pub fn es_protegido(j: &Json) -> bool {
    j["binam"] == MARCA
}

pub(crate) struct Proteccion {
    cifrado: Cifrado,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
}

impl Proteccion {
    /// Sal nueva y aleatoria por cada contraseña que se pone.
    pub(crate) fn nueva(password: &str) -> Result<Self, String> {
        let largo = password.chars().count();
        if largo < 12 {
            return Err(CORTA.into());
        }
        if largo > MAX_PASSWORD {
            return Err(LARGA.into());
        }
        let mut salt = [0; SAL];
        getrandom::getrandom(&mut salt).map_err(|_| DANADO)?;
        let cifrado = Cifrado::derivar_con(&salt, password, M, T, P)?;
        Ok(Self { cifrado, m: M, t: T, p: P, salt: STANDARD.encode(salt) })
    }

    /// El texto del archivo protegido (nonce nuevo en cada llamada).
    pub(crate) fn sellar(&self, proyecto: &(impl serde::Serialize + ?Sized)) -> Result<String, String> {
        let claro = Zeroizing::new(serde_json::to_vec(proyecto).map_err(|_| DANADO)?);
        let datos = self.cifrado.sellar(CLASE, &cabecera(self.m, self.t, self.p, &self.salt), &claro)?;
        serde_json::to_string(&Sobre {
            binam: MARCA.into(),
            v: 1,
            kdf: "argon2id".into(),
            m: self.m,
            t: self.t,
            p: self.p,
            salt: self.salt.clone(),
            datos: STANDARD.encode(datos),
        })
        .map_err(|_| DANADO.into())
    }
}

/// Descifra un sobre. Los límites se comprueban antes de reservar memoria para la derivación.
pub(crate) fn abrir(sobre: &Json, password: &str) -> Result<(Json, Proteccion), String> {
    let sobre = Sobre::deserialize(sobre).map_err(|_| DANADO)?;
    if sobre.binam != MARCA
        || sobre.v != 1
        || sobre.kdf != "argon2id"
        || !M_LIMITES.contains(&sobre.m)
        || !T_LIMITES.contains(&sobre.t)
        || !P_LIMITES.contains(&sobre.p)
    {
        return Err(DANADO.into());
    }
    let salt = STANDARD.decode(&sobre.salt).map_err(|_| DANADO)?;
    if salt.len() != SAL {
        return Err(DANADO.into());
    }
    let datos = STANDARD.decode(&sobre.datos).map_err(|_| DANADO)?;
    if password.chars().count() > MAX_PASSWORD {
        return Err(MAL.into());
    }
    let cifrado = Cifrado::derivar_con(&salt, password, sobre.m, sobre.t, sobre.p)?;
    let aad = cabecera(sobre.m, sobre.t, sobre.p, &sobre.salt);
    let claro = Zeroizing::new(cifrado.descifrar(CLASE, &aad, datos).map_err(|_| MAL)?);
    let proyecto = serde_json::from_slice(&claro).map_err(|_| DANADO)?;
    Ok((proyecto, Proteccion { cifrado, m: sobre.m, t: sobre.t, p: sobre.p, salt: sobre.salt }))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    const CLAVE: &str = "contraseña larga de pruebas";

    fn sobre() -> (Json, String) {
        let p = Proteccion::nueva(CLAVE).unwrap();
        let texto = p.sellar(&json!({ "name": "SECRETO-DEL-INFORME", "tables": {} })).unwrap();
        (serde_json::from_str(&texto).unwrap(), texto)
    }

    #[test]
    fn ida_y_vuelta_sin_texto_en_claro_y_con_nonce_nuevo() {
        let (j, texto) = sobre();
        assert!(es_protegido(&j));
        assert!(!texto.contains("SECRETO") && !texto.contains(CLAVE));
        let (claro, p) = abrir(&j, CLAVE).unwrap();
        assert_eq!(claro["name"], "SECRETO-DEL-INFORME");
        assert_ne!(p.sellar(&claro).unwrap(), texto, "cada guardado usa un nonce nuevo");
    }

    #[test]
    fn contrasena_erronea_manipulacion_y_parametros_hostiles() {
        let (j, _) = sobre();
        assert_eq!(abrir(&j, "otra contraseña larga").err().unwrap(), MAL);
        assert_eq!(Proteccion::nueva("corta").err().unwrap(), CORTA);
        for (campo, valor) in [
            ("m", json!(20000)),
            ("t", json!(4)),
            ("p", json!(2)),
            ("salt", json!(STANDARD.encode([0u8; SAL]))),
        ] {
            let mut tocado = j.clone();
            tocado[campo] = valor;
            assert_eq!(abrir(&tocado, CLAVE).err().unwrap(), MAL, "{campo}");
        }
        let mut datos = STANDARD.decode(j["datos"].as_str().unwrap()).unwrap();
        *datos.last_mut().unwrap() ^= 1;
        for datos in [STANDARD.encode(&datos), STANDARD.encode([1u8; 3]), String::new()] {
            let mut tocado = j.clone();
            tocado["datos"] = json!(datos);
            assert_eq!(abrir(&tocado, CLAVE).err().unwrap(), MAL);
        }
        // nada de esto llega a derivar: un archivo hostil no puede pedir memoria ni tiempo sin límite
        for (campo, valor) in [
            ("m", json!(u32::MAX)),
            ("m", json!(8)),
            ("m", json!(0)),
            ("m", json!(19455)),
            ("m", json!(262145)),
            ("m", json!(-1)),
            ("m", json!(4294967296u64)),
            ("t", json!(0)),
            ("t", json!(7)),
            ("p", json!(0)),
            ("p", json!(5)),
            ("v", json!(0)),
            ("v", json!("1")),
            ("binam", json!("otro")),
            ("kdf", json!("argon2i")),
            ("t", json!(1000)),
            ("t", json!(1)),
            ("p", json!(64)),
            ("v", json!(2)),
            ("kdf", json!("scrypt")),
            ("salt", json!("!!!")),
            ("salt", json!("AAAA")),
            ("datos", json!(5)),
            ("extra", json!(1)),
        ] {
            let mut tocado = j.clone();
            tocado[campo] = valor;
            assert_eq!(abrir(&tocado, CLAVE).err().unwrap(), DANADO, "{campo}");
        }
    }
}
