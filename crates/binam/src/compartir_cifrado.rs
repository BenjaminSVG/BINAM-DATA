use ring::{aead, hmac};
use zeroize::Zeroizing;

pub(super) const ERROR: &str = "El archivo protegido está dañado o fue manipulado.";
pub(super) const INCORRECTA: &str = "La contraseña es incorrecta o la protección de la carpeta fue manipulada.";
pub(super) const CORTA: &str = "La contraseña debe tener al menos 12 caracteres.";
pub(super) const SAL: usize = 16;
pub(super) const EXTRA: u64 = (aead::NONCE_LEN + aead::MAX_TAG_LEN) as u64;
const VERIFICACION: &[u8] = b"binam-carpeta-v1";

pub(super) struct Cifrado(Zeroizing<[u8; 64]>);

impl Cifrado {
    fn derivar(sal: &[u8], password: &str) -> Result<Self, String> {
        Self::derivar_con(sal, password, 19 * 1024, 2, 1)
    }

    /// `m` en KiB. Quien llama con parámetros leídos de un archivo ya los ha acotado.
    pub(super) fn derivar_con(sal: &[u8], password: &str, m: u32, t: u32, p: u32) -> Result<Self, String> {
        let params = argon2::Params::new(m, t, p, Some(64))
            .map_err(|_| ERROR)?;
        let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
        let mut clave = Zeroizing::new([0; 64]);
        argon.hash_password_into(password.as_bytes(), sal, &mut clave[..]).map_err(|_| ERROR)?;
        Ok(Self(clave))
    }

    pub(super) fn crear(password: &str) -> Result<(Self, Vec<u8>), String> {
        if password.chars().count() < 12 {
            return Err(CORTA.into());
        }
        let mut sal = [0; SAL];
        getrandom::getrandom(&mut sal).map_err(|_| ERROR)?;
        let cifrado = Self::derivar(&sal, password)?;
        let mut marcador = sal.to_vec();
        marcador.extend(cifrado.sellar(VERIFICACION, &sal, b"")?);
        Ok((cifrado, marcador))
    }

    pub(super) fn abrir(marcador: &[u8], password: &str) -> Result<Self, String> {
        let (sal, prueba) = marcador.split_at(SAL);
        let cifrado = Self::derivar(sal, password)?;
        cifrado.descifrar(VERIFICACION, sal, prueba.to_vec()).map_err(|_| INCORRECTA)?;
        Ok(cifrado)
    }

    pub(super) fn id(&self, bytes: &[u8]) -> String {
        let clave = hmac::Key::new(hmac::HMAC_SHA256, &self.0[32..]);
        hmac::sign(&clave, bytes).as_ref().iter().map(|x| format!("{x:02x}")).collect()
    }

    fn llave(&self) -> Result<aead::LessSafeKey, String> {
        aead::UnboundKey::new(&aead::AES_256_GCM, &self.0[..32])
            .map(aead::LessSafeKey::new)
            .map_err(|_| ERROR.into())
    }

    pub(super) fn sellar(&self, clase: &[u8], id: &[u8], bytes: &[u8]) -> Result<Vec<u8>, String> {
        let mut nonce = [0; aead::NONCE_LEN];
        getrandom::getrandom(&mut nonce).map_err(|_| ERROR)?;
        let mut salida = bytes.to_vec();
        let aad = [clase, id].concat();
        let tag = self.llave()?.seal_in_place_separate_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(aad), &mut salida)
            .map_err(|_| ERROR)?;
        salida.extend_from_slice(tag.as_ref());
        Ok([nonce.as_slice(), &salida].concat())
    }

    pub(super) fn descifrar(&self, clase: &[u8], id: &[u8], mut bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        let nonce: [u8; aead::NONCE_LEN] = bytes.get(..aead::NONCE_LEN).ok_or(ERROR)?
            .try_into().map_err(|_| ERROR)?;
        let aad = [clase, id].concat();
        let abierto = self.llave()?.open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(aad), &mut bytes[aead::NONCE_LEN..])
            .map_err(|_| ERROR)?;
        let largo = abierto.len();
        bytes.truncate(aead::NONCE_LEN + largo);
        bytes.drain(..aead::NONCE_LEN);
        Ok(bytes)
    }
}
