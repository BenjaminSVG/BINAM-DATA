use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

pub const MAX_SOBRE: usize = 64 * 1024;
pub const MAX_SETUP: u64 = 100 * 1024 * 1024;
pub const DOMINIO: &[u8] = b"binam-data-actualizacion-v1\n";
#[cfg(not(feature = "prueba-actualizador"))]
pub const CLAVES_PUBLICAS: &[[u8; 32]] = &[
    // Principal.
    [
        146, 96, 9, 136, 213, 207, 41, 231, 59, 46, 196, 146, 230, 18, 106, 91, 222, 84, 141, 163,
        175, 191, 255, 139, 58, 30, 16, 226, 181, 7, 94, 49,
    ],
    // Reserva.
    [
        107, 243, 87, 203, 98, 255, 210, 148, 242, 222, 175, 168, 122, 84, 137, 117, 11, 30, 54,
        16, 60, 210, 237, 188, 157, 150, 115, 40, 137, 229, 56, 98,
    ],
];

#[cfg(any(feature = "prueba-actualizador", feature = "distribucion", test))]
const CLAVE_PRUEBA: [u8; 32] = [
    215, 90, 152, 1, 130, 177, 10, 183, 213, 75, 254, 211, 201, 100, 7, 58, 14, 225, 114, 243, 218,
    166, 35, 37, 175, 2, 26, 104, 247, 7, 81, 26,
];

#[cfg(feature = "prueba-actualizador")]
pub const CLAVES_PUBLICAS: &[[u8; 32]] = &[CLAVE_PRUEBA];

/// Codificaciones de los puntos de orden pequeño, sin el bit de signo. Con una de ellas como clave
/// pública (por ejemplo, una matriz de ceros sin rellenar) se puede falsificar una firma sin clave privada.
const PUNTOS_DEBILES: [[u8; 32]; 7] = {
    let mut menos_uno = [255; 32];
    menos_uno[0] = 236;
    menos_uno[31] = 127;
    let mut cero_no_canonico = menos_uno;
    cero_no_canonico[0] = 237;
    let mut uno_no_canonico = menos_uno;
    uno_no_canonico[0] = 238;
    let mut uno = [0; 32];
    uno[0] = 1;
    [
        [0; 32],
        uno,
        menos_uno,
        cero_no_canonico,
        uno_no_canonico,
        [
            38, 232, 149, 143, 194, 178, 39, 176, 69, 195, 244, 137, 242, 239, 152, 240, 213, 223,
            172, 5, 211, 198, 51, 57, 177, 56, 2, 136, 109, 83, 252, 5,
        ],
        [
            199, 23, 106, 112, 61, 77, 216, 79, 186, 60, 11, 118, 13, 16, 103, 15, 42, 32, 83, 250,
            44, 57, 204, 198, 78, 199, 253, 119, 146, 172, 3, 122,
        ],
    ]
};

const fn clave_debil(clave: &[u8; 32]) -> bool {
    let mut sin_signo = *clave;
    sin_signo[31] &= 127;
    let mut i = 0;
    while i < PUNTOS_DEBILES.len() {
        if !claves_distintas(&sin_signo, &PUNTOS_DEBILES[i]) {
            return true;
        }
        i += 1;
    }
    false
}

const fn claves_distintas(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(any(feature = "distribucion", test))]
const fn claves_de_distribucion(claves: &[[u8; 32]]) -> bool {
    claves.len() == 2
        && !clave_debil(&claves[0])
        && !clave_debil(&claves[1])
        && claves_distintas(&claves[0], &claves[1])
        && claves_distintas(&claves[0], &CLAVE_PRUEBA)
        && claves_distintas(&claves[1], &CLAVE_PRUEBA)
}

#[cfg(feature = "distribucion")]
const _: () = assert!(
    claves_de_distribucion(CLAVES_PUBLICAS),
    "La distribución requiere exactamente dos claves públicas distintas y válidas, y excluye la clave de prueba RFC 8032."
);

#[test]
fn distribucion_exige_dos_claves_distintas_y_excluye_la_de_prueba() {
    let primera = [1; 32];
    let segunda = [2; 32];
    assert!(!claves_de_distribucion(&[primera, [0; 32]]));
    assert!(!claves_de_distribucion(&[[0; 32], segunda]));
    assert!(!claves_de_distribucion(&[]));
    assert!(!claves_de_distribucion(&[primera]));
    assert!(!claves_de_distribucion(&[primera, primera]));
    assert!(!claves_de_distribucion(&[CLAVE_PRUEBA, primera]));
    assert!(!claves_de_distribucion(&[primera, CLAVE_PRUEBA]));
    assert!(!claves_de_distribucion(&[primera, segunda, [3; 32]]));
    assert!(claves_de_distribucion(&[primera, segunda]));
}

pub fn instalacion_automatica() -> bool {
    cfg!(any(
        feature = "instalacion-automatica",
        feature = "prueba-actualizador"
    )) && !CLAVES_PUBLICAS.is_empty()
        && instalacion_actual() == Instalacion::Personal
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sobre {
    pub contenido: String,
    pub firma: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifiesto {
    pub esquema: u32,
    pub producto: String,
    pub version: String,
    pub setup: Setup,
    pub notas: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub tamano: u64,
    pub sha256: String,
}

pub fn version(texto: &str) -> Option<[u32; 3]> {
    let mut valores = [0; 3];
    let mut partes = texto.split('.');
    for valor in &mut valores {
        let parte = partes.next()?;
        if parte.is_empty()
            || (parte.len() > 1 && parte.starts_with('0'))
            || !parte.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        *valor = parte.parse().ok()?;
    }
    partes.next().is_none().then_some(valores)
}

pub fn mensaje(contenido: &[u8]) -> Vec<u8> {
    [DOMINIO, contenido].concat()
}

pub fn verificar(
    bytes: &[u8],
    claves: &[[u8; 32]],
    instalada: &str,
) -> Result<Option<Manifiesto>, &'static str> {
    verificar_desde(bytes, claves, instalada, None)
}

/// `vista` es la versión más alta que este equipo ya verificó. Un manifiesto anterior a ella, aunque
/// esté bien firmado, es una reemisión que oculta la versión nueva.
pub fn verificar_desde(
    bytes: &[u8],
    claves: &[[u8; 32]],
    instalada: &str,
    vista: Option<&str>,
) -> Result<Option<Manifiesto>, &'static str> {
    if bytes.len() > MAX_SOBRE {
        return Err("El manifiesto es demasiado grande.");
    }
    let sobre: Sobre = serde_json::from_slice(bytes).map_err(|_| "Sobre inválido.")?;
    let contenido = STANDARD
        .decode(sobre.contenido)
        .map_err(|_| "Contenido inválido.")?;
    let firma = STANDARD
        .decode(sobre.firma)
        .map_err(|_| "Firma inválida.")?;
    let mensaje = mensaje(&contenido);
    if !claves.iter().filter(|clave| !clave_debil(clave)).any(|clave| {
        UnparsedPublicKey::new(&ED25519, clave)
            .verify(&mensaje, &firma)
            .is_ok()
    }) {
        return Err("La firma de la actualización no es válida.");
    }
    let manifiesto: Manifiesto =
        serde_json::from_slice(&contenido).map_err(|_| "Manifiesto inválido.")?;
    if manifiesto.esquema != 1 || manifiesto.producto != "binam-data" {
        return Err("El manifiesto no corresponde a Binam Data.");
    }
    let nueva = version(&manifiesto.version).ok_or("Versión nueva inválida.")?;
    let actual = version(instalada).ok_or("Versión instalada inválida.")?;
    if vista.and_then(version).is_some_and(|vista| nueva < vista) {
        return Err("El servidor ofrece una versión anterior a otra ya anunciada.");
    }
    if nueva <= actual {
        return Ok(None);
    }
    let setup = &manifiesto.setup;
    if !(1..=MAX_SETUP).contains(&setup.tamano)
        || setup.sha256.len() != 64
        || !setup
            .sha256
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        || manifiesto.notas.len() > 4096
    {
        return Err("Datos de descarga inválidos.");
    }
    Ok(Some(manifiesto))
}

pub fn medir_setup(mut archivo: impl Read) -> Result<Setup, &'static str> {
    let mut hash = Sha256::new();
    let mut bloque = [0; 16 * 1024];
    let mut tamano = 0;
    loop {
        let leidos = archivo
            .read(&mut bloque)
            .map_err(|_| "No se pudo leer el instalador.")?;
        if leidos == 0 {
            break;
        }
        tamano += leidos as u64;
        if tamano > MAX_SETUP {
            return Err("El instalador es demasiado grande.");
        }
        hash.update(&bloque[..leidos]);
    }
    if tamano == 0 {
        return Err("El instalador está vacío.");
    }
    Ok(Setup {
        tamano,
        sha256: format!("{:x}", hash.finalize()),
    })
}

/// Comprueba el recurso `ProductVersion` del instalador, para no firmar un Setup antiguo como versión nueva.
pub fn setup_declara_version(setup: &[u8], version: &str) -> bool {
    let utf16 = |texto: &str| texto.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let clave = utf16("ProductVersion\0");
    let valor = utf16(&format!("{version}\0"));
    let mut posiciones = setup
        .windows(clave.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == clave)
        .map(|(i, _)| i + clave.len());
    posiciones.next().is_some_and(|i| setup[i..].starts_with(&valor)) && posiciones.next().is_none()
}

pub fn verificar_setup(archivo: impl Read, esperado: &Setup) -> Result<(), &'static str> {
    let medido = medir_setup(archivo)?;
    if medido.tamano != esperado.tamano {
        return Err("El tamaño del instalador no coincide.");
    }
    if medido.sha256 != esperado.sha256 {
        return Err("La huella del instalador no coincide.");
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Instalacion {
    Personal,
    Todos,
    Portable,
}

pub fn tipo_instalacion(exe: &Path, personal: Option<&Path>, todos: Option<&Path>) -> Instalacion {
    let coincide = |ruta: Option<&Path>| {
        exe.parent().zip(ruta).is_some_and(|(carpeta, instalada)| {
            carpeta
                .to_string_lossy()
                .eq_ignore_ascii_case(&instalada.to_string_lossy())
        })
    };
    if coincide(personal) {
        Instalacion::Personal
    } else if coincide(todos) {
        Instalacion::Todos
    } else {
        Instalacion::Portable
    }
}

pub fn instalacion_actual() -> Instalacion {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::*;
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let ruta = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Binam Data");
        let nombre = wide("InstallLocation");
        let leer = |raiz: HKEY| {
            let mut buffer = vec![0u16; 32768];
            let mut bytes = (buffer.len() * 2) as u32;
            let status = unsafe {
                RegGetValueW(
                    raiz,
                    ruta.as_ptr(),
                    nombre.as_ptr(),
                    RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
                    std::ptr::null_mut(),
                    buffer.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            if status != 0 {
                return None;
            }
            let largo = buffer.iter().position(|&c| c == 0)?;
            std::fs::canonicalize(String::from_utf16(&buffer[..largo]).ok()?).ok()
        };
        if let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) {
            if !exe.file_name().is_some_and(|nombre| {
                nombre
                    .to_string_lossy()
                    .eq_ignore_ascii_case("BinamData.exe")
            }) {
                return Instalacion::Portable;
            }
            return tipo_instalacion(
                &exe,
                leer(HKEY_CURRENT_USER).as_deref(),
                leer(HKEY_LOCAL_MACHINE).as_deref(),
            );
        }
    }
    Instalacion::Portable
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn clave(byte: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[byte; 32]).unwrap()
    }

    fn publica(clave: &Ed25519KeyPair) -> [u8; 32] {
        clave.public_key().as_ref().try_into().unwrap()
    }

    fn sobre(clave: &Ed25519KeyPair, esquema: u32, producto: &str, version: &str) -> Sobre {
        let contenido = serde_json::to_vec(&Manifiesto {
            esquema,
            producto: producto.into(),
            version: version.into(),
            setup: medir_setup(&b"instalador"[..]).unwrap(),
            notas: "Corrección".into(),
        })
        .unwrap();
        Sobre {
            firma: STANDARD.encode(clave.sign(&mensaje(&contenido)).as_ref()),
            contenido: STANDARD.encode(contenido),
        }
    }

    #[test]
    fn valida_ambas_claves_y_rechaza_alteraciones() {
        let principal = clave(1);
        let reserva = clave(2);
        let claves = [publica(&principal), publica(&reserva)];
        let verificar_sobre = |s| verificar(&serde_json::to_vec(&s).unwrap(), &claves, "0.9.0");
        for clave in [&principal, &reserva] {
            assert!(verificar_sobre(sobre(clave, 1, "binam-data", "0.10.0"))
                .unwrap()
                .is_some());
        }
        let mut alterado = sobre(&principal, 1, "binam-data", "0.10.0");
        let mut bytes = STANDARD.decode(&alterado.contenido).unwrap();
        bytes[0] ^= 1;
        alterado.contenido = STANDARD.encode(bytes);
        assert!(verificar_sobre(alterado).is_err());
        assert!(verificar_sobre(sobre(&clave(3), 1, "binam-data", "0.10.0")).is_err());
        assert!(verificar_sobre(sobre(&principal, 2, "binam-data", "0.10.0")).is_err());
        assert!(verificar_sobre(sobre(&principal, 1, "otro", "0.10.0")).is_err());
        for antigua in ["0.9.0", "0.8.9"] {
            assert!(verificar_sobre(sobre(&principal, 1, "binam-data", antigua))
                .unwrap()
                .is_none());
        }
        assert!(verificar(&vec![0; MAX_SOBRE + 1], &claves, "0.9.0").is_err());
    }

    #[test]
    fn una_clave_de_orden_pequeno_no_acepta_firmas_falsificadas() {
        // R = identidad y S = 0: con la clave [0; 32] valida cerca de uno de cada cuatro mensajes.
        let mut firma = [0; 64];
        firma[0] = 1;
        for intento in 0..128 {
            let contenido = serde_json::to_vec(&Manifiesto {
                esquema: 1,
                producto: "binam-data".into(),
                version: "9.9.9".into(),
                setup: medir_setup(&b"malicioso"[..]).unwrap(),
                notas: intento.to_string(),
            })
            .unwrap();
            let falso = serde_json::to_vec(&Sobre {
                contenido: STANDARD.encode(contenido),
                firma: STANDARD.encode(firma),
            })
            .unwrap();
            for mut debil in PUNTOS_DEBILES {
                assert!(verificar(&falso, &[debil], "0.1.0").is_err());
                debil[31] |= 128;
                assert!(verificar(&falso, &[debil], "0.1.0").is_err());
            }
        }
    }

    #[test]
    fn rechaza_un_manifiesto_firmado_anterior_al_ya_visto() {
        let principal = clave(1);
        let claves = [publica(&principal)];
        let probar = |version: &str, vista| {
            let bytes = serde_json::to_vec(&sobre(&principal, 1, "binam-data", version)).unwrap();
            verificar_desde(&bytes, &claves, "0.1.0", vista)
        };
        assert!(probar("0.1.1", Some("0.1.2")).is_err());
        assert!(probar("0.1.0", Some("0.1.2")).is_err());
        assert!(probar("0.1.2", Some("0.1.2")).unwrap().is_some());
        assert!(probar("0.1.3", Some("0.1.2")).unwrap().is_some());
        assert!(probar("0.1.1", None).unwrap().is_some());
        // un ajuste dañado no bloquea las versiones nuevas
        assert!(probar("0.1.1", Some("no es una versión")).unwrap().is_some());
    }

    #[test]
    fn rechaza_firma_maleada_y_campos_repetidos_o_ajenos() {
        let principal = clave(1);
        let claves = [publica(&principal)];
        let original = sobre(&principal, 1, "binam-data", "0.2.0");
        // S + L: la misma firma en otra codificación
        const L: [u8; 32] = [
            0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9,
            0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
        ];
        let mut firma = STANDARD.decode(&original.firma).unwrap();
        let mut acarreo = 0u16;
        for (byte, suma) in firma[32..].iter_mut().zip(L) {
            acarreo += u16::from(*byte) + u16::from(suma);
            *byte = acarreo as u8;
            acarreo >>= 8;
        }
        let maleada = Sobre { firma: STANDARD.encode(firma), ..original.clone() };
        assert!(verificar(&serde_json::to_vec(&maleada).unwrap(), &claves, "0.1.0").is_err());

        let texto = serde_json::to_string(&original).unwrap();
        let extra = texto.replacen('{', r#"{"url":"https://example.invalid","#, 1);
        let repetido = texto.replacen('{', r#"{"firma":"","#, 1);
        for alterado in [extra, repetido] {
            assert!(verificar(alterado.as_bytes(), &claves, "0.1.0").is_err());
        }
        assert!(verificar(texto.as_bytes(), &claves, "0.1.0").unwrap().is_some());
    }

    #[test]
    fn no_firma_un_instalador_de_otra_version() {
        let recurso = |version: &str| {
            format!("MZ ProductVersion\0{version}\0")
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        };
        assert!(setup_declara_version(&recurso("0.1.1"), "0.1.1"));
        assert!(!setup_declara_version(&recurso("0.1.0"), "0.1.1"));
        assert!(!setup_declara_version(&recurso("0.1.10"), "0.1.1"));
        assert!(!setup_declara_version(b"sin recurso", "0.1.1"));
        let doble = [recurso("0.1.1"), recurso("0.1.0")].concat();
        assert!(!setup_declara_version(&doble, "0.1.1"));
    }

    #[test]
    fn solo_la_ruta_hkcu_correspondiente_es_personal() {
        let exe = Path::new("personal/BinamData.exe");
        assert_eq!(
            tipo_instalacion(exe, Some(Path::new("PERSONAL")), None),
            Instalacion::Personal
        );
        assert_eq!(
            tipo_instalacion(exe, Some(Path::new("otra")), Some(Path::new("personal"))),
            Instalacion::Todos
        );
        assert_eq!(tipo_instalacion(exe, None, None), Instalacion::Portable);
    }

    #[test]
    fn versiones_de_escritorio_y_servidor_coinciden() {
        let escritorio = include_str!("../../binam-desktop/Cargo.toml");
        let version = escritorio
            .lines()
            .find_map(|linea| linea.strip_prefix("version = \""))
            .and_then(|s| s.strip_suffix('"'));
        assert_eq!(version, Some(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn verifica_tamano_y_hash() {
        let setup = medir_setup(&b"ab"[..]).unwrap();
        assert!(verificar_setup(&b"ab"[..], &setup).is_ok());
        assert!(verificar_setup(&b"a"[..], &setup).is_err());
        assert!(verificar_setup(&b"ac"[..], &setup).is_err());
    }
}
