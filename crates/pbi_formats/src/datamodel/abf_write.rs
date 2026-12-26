//! Escritor de ABF sin comprimir (inverso de `abf::Abf::parse`), con la misma disposicion que Desktop (notes/37 seccion 4.2):
//! pagina 0 = firma + cabecera XML UTF-16LE; archivos virtuales contiguos desde 4096; `LOG` el ultimo; directorio virtual (XML
//! UTF-8) alineado a pagina. Aceptacion por Desktop: pendiente (peticion D4); lo verificado es la lectura por el lector propio y
//! por pbixray.

use super::abf::{HEADER_LEN, PAGE, SIGNATURE};

pub struct AbfBuilder {
    /// Carpeta de persistencia (`\\?\C:\...\Data\<guid>.19.db`): prefijo de las rutas logicas de los archivos.
    pub root: String,
    pub db_name: String,
    pub object_id: String,
    pub backup_object_id: String,
    pub timestamp: u64,
    /// ObjectVersion y PersistLocation del grupo de la base de datos (Desktop: 3 y 2; la carpeta es `<guid>.<persist>.db`, el xml `<guid>.<version>.db.xml`).
    pub object_version: i32,
    pub persist_location: i32,
    /// Archivos de la base de datos (ruta relativa a `root`, p. ej. `metadata.sqlitedb` o `T (10).tbl\3.T (10).C (45).dictionary`).
    pub files: Vec<(String, Vec<u8>)>,
    /// Archivos del primer grupo (fuera de la carpeta `.db`): `<guid>.19.db.xml` y `19.CryptKey.bin`, ya con su ruta relativa a `Data`.
    pub head_files: Vec<(String, Vec<u8>)>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn utf16(s: &str, bom: bool) -> Vec<u8> {
    let mut o = Vec::with_capacity(s.len() * 2 + 2);
    if bom {
        o.extend_from_slice(&[0xFF, 0xFE]);
    }
    for u in s.encode_utf16() {
        o.extend_from_slice(&u.to_le_bytes());
    }
    o
}

pub fn filetime_now() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (d + 11_644_473_600) * 10_000_000
}

/// Identificador de almacenamiento de 20 caracteres hexadecimales en mayuscula (como los de las muestras), derivado de un contador.
fn storage_id(seed: u64, n: usize) -> String {
    let mut x = seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    let y = x.wrapping_mul(0x94D0_49BB_1331_11EB) ^ (n as u64) << 16;
    format!("{:016X}{:04X}", x, y & 0xFFFF)
}

impl AbfBuilder {
    pub fn build(&self) -> Vec<u8> {
        let ds_root = self.root.rsplit_once('\\').map(|(a, _)| a.to_string()).unwrap_or_default();
        // (ruta logica, contenido)
        let mut logical: Vec<(String, &Vec<u8>)> = Vec::new();
        for (p, b) in &self.head_files {
            logical.push((format!("{}\\{}", ds_root, p), b));
        }
        let head_n = logical.len();
        for (p, b) in &self.files {
            logical.push((format!("{}\\{}", self.root, p), b));
        }
        let ids: Vec<String> = (0..logical.len()).map(|i| storage_id(self.timestamp, i)).collect();

        // LOG
        let mut log = String::new();
        log.push_str("<BackupLog><BackupRestoreSyncVersion>11.53</BackupRestoreSyncVersion>");
        log.push_str(&format!("<ServerRoot>{}</ServerRoot>", esc(&ds_root)));
        log.push_str("<SvrEncryptPwdFlag>true</SvrEncryptPwdFlag><ServerEnableBinaryXML>false</ServerEnableBinaryXML><ServerEnableCompression>false</ServerEnableCompression><CompressionFlag>false</CompressionFlag><EncryptionFlag>false</EncryptionFlag>");
        log.push_str(&format!("<ObjectName>{0}</ObjectName><ObjectId>{0}</ObjectId>", esc(&self.db_name)));
        log.push_str("<Write>ReadWrite</Write><OlapInfo>false</OlapInfo><IsTabular>true</IsTabular><Collations/><Languages><Language>1033</Language></Languages><FileGroups>");
        let group = |class: i32, ver: i32, loc: i32, oid: &str, from: usize, to: usize, log: &mut String| {
            log.push_str(&format!(
                "<FileGroup><Class>{class}</Class><ID>{0}</ID><Name>{0}</Name><ObjectVersion>{ver}</ObjectVersion><PersistLocation>{loc}</PersistLocation><PersistLocationPath>{1}</PersistLocationPath><StorageLocationPath/><ObjectID>{oid}</ObjectID><FileList>",
                esc(&self.db_name),
                esc(&self.root)
            ));
            for i in from..to {
                log.push_str(&format!(
                    "<BackupFile><Path>{}</Path><StoragePath>{}</StoragePath><LastWriteTime>{}</LastWriteTime><Size>{}</Size></BackupFile>",
                    esc(&logical[i].0),
                    ids[i],
                    self.timestamp,
                    logical[i].1.len()
                ));
            }
            log.push_str("</FileList></FileGroup>");
        };
        group(100002, self.object_version, self.persist_location, &self.object_id, 0, head_n, &mut log);
        group(100069, -1, -1, "00000000-0000-0000-0000-000000000000", head_n, logical.len(), &mut log);
        log.push_str("</FileGroups></BackupLog>");
        let log_bytes = utf16(&log, true);

        // archivos virtuales: ADDITIONAL_LOG, PARTITIONS, datos, LOG
        let additional = utf16("<Property><ProductName>Default</ProductName></Property>", true);
        let partitions = utf16("<Partitions/>", true);
        let mut vfiles: Vec<(String, &[u8])> = vec![("ADDITIONAL_LOG".into(), &additional), ("PARTITIONS".into(), &partitions)];
        for (i, (_, b)) in logical.iter().enumerate() {
            vfiles.push((ids[i].clone(), b.as_slice()));
        }
        vfiles.push(("LOG".into(), &log_bytes));

        let mut body: Vec<u8> = Vec::new();
        let mut offs = Vec::new();
        for (_, b) in &vfiles {
            offs.push(PAGE + body.len());
            body.extend_from_slice(b);
        }
        let dir_off = (PAGE + body.len() + PAGE - 1) / PAGE * PAGE;
        let mut dir = String::from("<VirtualDirectory>");
        for ((p, b), off) in vfiles.iter().zip(&offs) {
            dir.push_str(&format!(
                "<BackupFile><Path>{p}</Path><Size>{}</Size><m_cbOffsetHeader>{off}</m_cbOffsetHeader><Delete>false</Delete><CreatedTimestamp>{t}</CreatedTimestamp><Access>{t}</Access><LastWriteTime>{t}</LastWriteTime></BackupFile>",
                b.len(),
                t = self.timestamp
            ));
        }
        dir.push_str("</VirtualDirectory>");

        let hdr = format!(
            "<BackupLog><BackupRestoreSyncVersion>140</BackupRestoreSyncVersion><Fault>false</Fault><faultcode>0</faultcode><ErrorCode>false</ErrorCode><EncryptionFlag>false</EncryptionFlag><EncryptionKey>0</EncryptionKey><ApplyCompression>false</ApplyCompression><m_cbOffsetHeader>{dir_off}</m_cbOffsetHeader><DataSize>{}</DataSize><Files>{}</Files><ObjectID>{}</ObjectID><m_cbOffsetData>{PAGE}</m_cbOffsetData></BackupLog>",
            dir.len(),
            vfiles.len(),
            esc(&self.backup_object_id)
        );
        let mut out = vec![0u8; dir_off];
        let mut sig = utf16(SIGNATURE, true);
        sig.truncate(HEADER_LEN);
        out[..sig.len()].copy_from_slice(&sig);
        let mut h = utf16(&hdr, false);
        h.resize(PAGE - HEADER_LEN, 0);
        // el resto de la pagina va a cero (medido en Desktop: NUL, no espacios)
        out[HEADER_LEN..PAGE].copy_from_slice(&h);
        out[PAGE..PAGE + body.len()].copy_from_slice(&body);
        out.extend_from_slice(dir.as_bytes());
        // Desktop rellena el final hasta un multiplo de pagina (el archivo original mide k * 4096)
        out.resize((out.len() + PAGE - 1) / PAGE * PAGE, 0);
        out
    }
}
