//! Internal credential store for future authenticated connectors.
#![allow(dead_code)]

use std::{io, ptr, slice};
use url::Url;
use windows_sys::Win32::{
    Foundation::ERROR_NOT_FOUND,
    Security::Credentials::{
        CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    },
};
use zeroize::Zeroizing;

pub(crate) struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub(crate) fn expose(&self) -> &[u8] {
        &self.0
    }
}

fn maps_target(provider: crate::maps::Provider) -> Vec<u16> {
    format!("Binam Data/maps/{}", provider.id())
        .encode_utf16()
        .chain([0])
        .collect()
}

pub(crate) fn write_maps(provider: crate::maps::Provider, secret: &Secret) -> io::Result<()> {
    write_target(maps_target(provider), secret)
}

pub(crate) fn read_maps(provider: crate::maps::Provider) -> io::Result<Option<Secret>> {
    read_target(maps_target(provider))
}

pub(crate) fn delete_maps(provider: crate::maps::Provider) -> io::Result<()> {
    delete_target(maps_target(provider))
}

fn target(origin: &str) -> io::Result<Vec<u16>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "Se requiere un origen HTTPS");
    let url = Url::parse(origin).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(format!("Binam Data/{}", url.origin().ascii_serialization())
        .encode_utf16()
        .chain([0])
        .collect())
}


fn sql_target(origin: &str) -> io::Result<Vec<u16>> {
    let validated = origin
        .strip_prefix("tds://")
        .and_then(|server| pq_m::sql_origin(server).ok());
    if validated.as_deref() != Some(origin) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Origen SQL inválido"));
    }
    Ok(format!("Binam Data/{origin}").encode_utf16().chain([0]).collect())
}

/// Basic credentials for Web.Contents / OData.Feed live under their own prefix (same blob layout as SQL).
fn web_target(origin: &str) -> io::Result<Vec<u16>> {
    if pq_m::web_origin(origin).ok().as_deref() != Some(origin) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Origen web inválido"));
    }
    Ok(format!("Binam Data/web/{origin}").encode_utf16().chain([0]).collect())
}

/// API keys for `ApiKeyName`, per HTTPS origin, apart from the Basic identity.
fn api_key_target(origin: &str) -> io::Result<Vec<u16>> {
    web_target(origin)?;
    Ok(format!("Binam Data/apikey/{origin}").encode_utf16().chain([0]).collect())
}

pub(crate) fn write_api_key(origin: &str, key: &str) -> io::Result<()> {
    if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Clave no válida"));
    }
    write_target(api_key_target(origin)?, &blob("", key))
}

pub(crate) fn read_api_key(origin: &str) -> Option<zeroize::Zeroizing<String>> {
    unblob(&read_target(api_key_target(origin).ok()?).ok()??).map(|(_, key)| zeroize::Zeroizing::new(key))
}

pub(crate) fn delete_api_key(origin: &str) -> io::Result<()> {
    delete_target(api_key_target(origin)?)
}

/// ODBC entries are keyed by the normalised connection string, which never holds a user or password.
fn odbc_target(path: &str) -> io::Result<Vec<u16>> {
    let secret = path.is_empty() || path.contains('\0') || !pq_m::odbc_strip_secrets(path).1.is_empty();
    if secret || path.len() > 2000 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Cadena de conexión no válida"));
    }
    Ok(format!("Binam Data/odbc/{path}").encode_utf16().chain([0]).collect())
}

/// An empty user means the Windows session (or whatever the driver does by itself).
pub(crate) fn write_odbc(path: &str, user: &str, password: &str) -> io::Result<()> {
    if [user, password].into_iter().any(|s| s.encode_utf16().count() > 256 || s.contains('\0')) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Credencial ODBC inválida"));
    }
    write_target(odbc_target(path)?, &blob(user, password))
}

pub(crate) fn read_odbc(path: &str) -> Option<(String, String)> {
    unblob(&read_target(odbc_target(path).ok()?).ok()??)
}

pub(crate) fn delete_odbc(path: &str) -> io::Result<()> {
    delete_target(odbc_target(path)?)
}

fn blob(user: &str, password: &str) -> Secret {
    let mut secret = Secret::new(Vec::with_capacity(2 + user.len() + password.len()));
    secret.0.extend_from_slice(&(user.len() as u16).to_le_bytes());
    secret.0.extend_from_slice(user.as_bytes());
    secret.0.extend_from_slice(password.as_bytes());
    secret
}

fn unblob(secret: &Secret) -> Option<(String, String)> {
    let (length, data) = secret.expose().split_at_checked(2)?;
    let len = u16::from_le_bytes(length.try_into().ok()?) as usize;
    let (user, password) = data.split_at_checked(len)?;
    Some((std::str::from_utf8(user).ok()?.to_owned(), std::str::from_utf8(password).ok()?.to_owned()))
}

/// SQL origins are `tds://…`; anything else is a web origin.
fn login_target(origin: &str) -> io::Result<Vec<u16>> {
    if origin.starts_with("tds://") { sql_target(origin) } else { web_target(origin) }
}

pub(crate) fn write_sql(origin: &str, user: &str, password: &str) -> io::Result<()> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "Credencial SQL inválida");
    if user.is_empty()
        || [user, password].into_iter().any(|s| s.encode_utf16().count() > 128 || s.contains('\0'))
    {
        return Err(invalid());
    }
    write_target(login_target(origin)?, &blob(user, password))
}

pub(crate) fn read_sql(origin: &str) -> Option<pq_m::SqlCredentials> {
    let (user, password) = unblob(&read_target(login_target(origin).ok()?).ok()??)?;
    Some(pq_m::SqlCredentials::new(user, password))
}

pub(crate) fn delete_sql(origin: &str) -> io::Result<()> {
    delete_target(login_target(origin)?)
}

/// Enumerate the targets that match `filter` (a `*` wildcard prefix) and call `visit` with each credential.
/// The Windows-owned blobs are wiped before being freed.
fn enumerate(filter: &str, mut visit: impl FnMut(&CREDENTIALW)) -> io::Result<()> {
    let filter: Vec<u16> = filter.encode_utf16().chain([0]).collect();
    let (mut count, mut raw) = (0u32, ptr::null_mut());
    if unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut raw) } == 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) { Ok(()) } else { Err(error) };
    }
    // CredEnumerateW returns one array of `count` pointers, freed once by CredFree.
    let items = unsafe { slice::from_raw_parts(raw, count as usize) };
    for item in items {
        let credential = unsafe { &**item };
        visit(credential);
        if credential.CredentialBlobSize != 0 {
            use zeroize::Zeroize;
            unsafe { slice::from_raw_parts_mut(credential.CredentialBlob, credential.CredentialBlobSize as usize) }.zeroize();
        }
    }
    unsafe { CredFree(raw.cast()) };
    Ok(())
}

fn target_name(credential: &CREDENTIALW) -> Option<String> {
    if credential.TargetName.is_null() {
        return None;
    }
    let mut len = 0;
    while unsafe { *credential.TargetName.add(len) } != 0 {
        len += 1;
    }
    String::from_utf16(unsafe { slice::from_raw_parts(credential.TargetName, len) }).ok()
}

/// Saved SQL origins with their user name. The password is never read out of the blob.
pub(crate) fn list_sql() -> io::Result<Vec<(String, String)>> {
    let mut found = Vec::new();
    for filter in ["Binam Data/tds://*", "Binam Data/web/*", "Binam Data/odbc/*", "Binam Data/apikey/*"] {
    enumerate(filter, |credential| {
        let Some(origin) = target_name(credential).and_then(|t| {
            if let Some(path) = t.strip_prefix("Binam Data/odbc/") {
                return Some(format!("odbc:{path}"));
            }
            if let Some(origin) = t.strip_prefix("Binam Data/apikey/") {
                return Some(format!("apikey:{origin}"));
            }
            t.strip_prefix("Binam Data/web/").or_else(|| t.strip_prefix("Binam Data/")).map(str::to_owned)
        }) else { return };
        if credential.Type != CRED_TYPE_GENERIC || credential.CredentialBlobSize < 2 {
            return;
        }
        let blob = unsafe { slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize) };
        let len = u16::from_le_bytes([blob[0], blob[1]]) as usize;
        if let Some(user) = blob.get(2..2 + len).and_then(|b| std::str::from_utf8(b).ok()) {
            found.push((origin, user.to_owned()));
        }
    })?;
    }
    found.sort();
    Ok(found)
}

/// Delete every credential Binam Data stored (SQL, HTTPS and AI keys). Returns how many were removed.
pub fn forget_all() -> io::Result<usize> {
    let mut targets = Vec::new();
    enumerate("Binam Data/*", |credential| {
        if credential.Type == CRED_TYPE_GENERIC {
            if let Some(name) = target_name(credential) {
                targets.push(name);
            }
        }
    })?;
    let mut removed = 0;
    for name in targets {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        if unsafe { CredDeleteW(wide.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0 {
            removed += 1;
        }
    }
    Ok(removed)
}

fn ai_target(base: &Url) -> Vec<u16> {
    format!("Binam Data/AI/{}", base.origin().ascii_serialization())
        .encode_utf16()
        .chain([0])
        .collect()
}

pub(crate) fn write(origin: &str, secret: &Secret) -> io::Result<()> {
    write_target(target(origin)?, secret)
}

fn github_target(client: &str) -> Vec<u16> {
    format!("Binam Data/GitHub/{client}").encode_utf16().chain([0]).collect()
}

pub(crate) fn write_github(client: &str, data: Vec<u8>) -> io::Result<()> {
    write_target(github_target(client), &Secret::new(data))
}

pub(crate) fn read_github(client: &str) -> io::Result<Option<Secret>> {
    read_target(github_target(client))
}

pub(crate) fn delete_github(client: &str) -> io::Result<()> {
    delete_target(github_target(client))
}

pub(crate) fn write_ai(base: &Url, secret: &Secret) -> io::Result<()> {
    write_target(ai_target(base), secret)
}

fn write_target(mut target: Vec<u16>, secret: &Secret) -> io::Result<()> {
    let bytes = secret.expose();
    if bytes.is_empty() || bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Tamaño de credencial inválido",
        ));
    }
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // CredWriteW reads both buffers synchronously and keeps its own copy.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn read(origin: &str) -> io::Result<Option<Secret>> {
    read_target(target(origin)?)
}

pub(crate) fn read_ai(base: &Url) -> io::Result<Option<Secret>> {
    read_target(ai_target(base))
}

fn read_target(target: Vec<u16>) -> io::Result<Option<Secret>> {
    use zeroize::Zeroize;

    let mut raw = ptr::null_mut();
    // On success, CredReadW returns one Windows-owned allocation freed by CredFree.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
            Ok(None)
        } else {
            Err(error)
        };
    }
    struct Allocation(*mut CREDENTIALW);
    impl Drop for Allocation {
        fn drop(&mut self) {
            // Windows owns this allocation, which stays valid until CredFree.
            unsafe {
                let credential = &*self.0;
                if credential.CredentialBlobSize != 0 {
                    slice::from_raw_parts_mut(
                        credential.CredentialBlob,
                        credential.CredentialBlobSize as usize,
                    )
                    .zeroize();
                }
                CredFree(self.0.cast());
            }
        }
    }
    let allocation = Allocation(raw);
    let credential = unsafe { &*allocation.0 };
    if credential.CredentialBlobSize == 0 {
        return Ok(None);
    }
    let bytes = unsafe {
        slice::from_raw_parts(
            credential.CredentialBlob,
            credential.CredentialBlobSize as usize,
        )
    };
    Ok(Some(Secret::new(bytes.to_vec())))
}

pub(crate) fn delete(origin: &str) -> io::Result<()> {
    delete_target(target(origin)?)
}

pub(crate) fn delete_ai(base: &Url) -> io::Result<()> {
    delete_target(ai_target(base))
}

fn delete_target(target: Vec<u16>) -> io::Result<()> {
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_keys_use_canonical_origins() {
        assert_eq!(
            target("https://EXAMPLE.invalid:443/").unwrap(),
            target("https://example.invalid").unwrap()
        );
        assert_ne!(
            target("https://example.invalid:8443").unwrap(),
            target("https://example.invalid").unwrap()
        );
        for invalid in [
            "http://example.invalid",
            "https://u:p@example.invalid",
            "https://example.invalid/a",
        ] {
            assert!(target(invalid).is_err());
        }
    }

    #[test]
    fn odbc_round_trip_without_secrets_in_the_key() {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let path = format!("driver={{Binam Data prueba}};server=prueba-{:032x}.invalid", u128::from_ne_bytes(nonce));
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = delete_odbc(&self.0);
            }
        }
        let path = Clean(path);
        assert!(read_odbc(&path.0).is_none());
        write_odbc(&path.0, "", "").unwrap();
        assert_eq!(read_odbc(&path.0), Some((String::new(), String::new())));
        write_odbc(&path.0, "ana", "clave;{rara}").unwrap();
        assert_eq!(read_odbc(&path.0), Some(("ana".into(), "clave;{rara}".into())));
        assert!(list_sql().unwrap().contains(&(format!("odbc:{}", path.0), "ana".into())));
        assert!(write_odbc("driver={x};pwd=secreto", "a", "b").is_err());
        delete_odbc(&path.0).unwrap();
        assert!(read_odbc(&path.0).is_none());
    }

    #[test]
    fn credential_manager_round_trip() {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let origin = format!("https://test-{:032x}.invalid", u128::from_ne_bytes(nonce));
        struct Clean(String);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = delete(&self.0);
            }
        }
        let origin = Clean(origin);
        assert!(read(&origin.0).unwrap().is_none());
        let secret = Secret::new(b"test only".to_vec());
        write(&origin.0, &secret).unwrap();
        assert!(read(&origin.0).unwrap().unwrap().expose() == secret.expose());
        delete(&origin.0).unwrap();
        assert!(read(&origin.0).unwrap().is_none());
    }
}
