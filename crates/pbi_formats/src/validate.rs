//! Reglas de compatibilidad de paquetes y modelos con Desktop.
#[cfg(feature = "datamodel")]
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

pub(crate) const MAX_ENTRIES: usize = 20_000;
const MAX_XML: u64 = 8 << 20;
const MAX_JSON: u64 = 32 << 20;
const MAX_CUSTOM_XML: u64 = 2 << 20;
const LIMIT: usize = 1000;
pub(crate) const CONTENT_TYPES: &str = "[Content_Types].xml";
const DEFINITION: &str = "Report/definition/";

pub(crate) fn is_settings_part(name: &str) -> bool {
    name.eq_ignore_ascii_case("Settings") || name.eq_ignore_ascii_case("Metadata")
}

pub(crate) fn is_json_object(bytes: &[u8]) -> bool {
    crate::decode_text(bytes)
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|value| value.is_object())
}

pub(crate) fn is_legacy_version(version: &str) -> bool {
    version == "0.1" || version.strip_prefix("1.").and_then(|minor| minor.parse::<u32>().ok()).is_some_and(|minor| minor < 28)
}

/// Desktop 2.161 exige SystemFlags=2 en los objetos de cada partición calculada.
#[cfg(feature = "datamodel")]
pub fn metadata(conn: &Connection) -> Result<(), String> {
    let invalid: Option<String> = conn.query_row(
        "SELECT COALESCE(t.Name, p.Name)
         FROM Partition p LEFT JOIN [Table] t ON t.ID = p.TableID
         WHERE p.Type = 2 AND (
             p.SystemFlags IS NOT 2 OR t.SystemFlags IS NOT 2 OR t.ID IN (
                 SELECT TableID FROM [Column] WHERE SystemFlags IS NOT 2
             )
         ) LIMIT 1",
        [],
        |row| row.get(0),
    ).optional().map_err(|e| format!("[OBC451] No se pudieron validar los metadatos del modelo ({e})"))?;
    if let Some(table) = invalid {
        return Err(format!("[OBC451] La tabla calculada {table} requiere SystemFlags=2 en la tabla, la partición y sus columnas"));
    }
    if conn.prepare("SELECT KPIID, FormatStringDefinitionID FROM Measure, KPI, FormatStringDefinition").is_ok() {
        let broken: Option<i64> = conn.query_row(
            "SELECT k.ID FROM KPI k WHERE NOT EXISTS (SELECT 1 FROM Measure m WHERE m.ID = k.MeasureID AND m.KPIID = k.ID)
             UNION ALL SELECT m.ID FROM Measure m WHERE m.KPIID <> 0 AND m.KPIID NOT IN (SELECT ID FROM KPI)
             UNION ALL SELECT f.ID FROM FormatStringDefinition f WHERE f.ObjectType = 8 AND (coalesce(f.Expression, '') = '' OR NOT EXISTS (SELECT 1 FROM Measure m WHERE m.ID = f.ObjectID AND m.FormatStringDefinitionID = f.ID))
             LIMIT 1",
            [],
            |row| row.get(0),
        ).optional().map_err(|e| format!("[OBC456] No se pudieron validar los KPI y formatos dinámicos ({e})"))?;
        if broken.is_some() {
            return Err("[OBC456] Un KPI o formato dinámico no enlaza con su medida".into());
        }
    }
    if conn.prepare("SELECT 1 FROM ColumnStorage, DictionaryStorage, AttributeHierarchyStorage").is_ok() {
        // Con vacios la jerarquia va materializada (tipo 0, con su tabla H$); con tipo 3 Desktop
        // cuenta un distinto de menos o devuelve MAX=0 (R123). Por valor necesitaria `.hidx`.
        let blank: Option<String> = conn.query_row(
            "SELECT COALESCE(c.ExplicitName, c.InferredName, '?') FROM ColumnStorage cs
             JOIN [Column] c ON c.ID = cs.ColumnID
             JOIN DictionaryStorage d ON d.ID = cs.DictionaryStorageID
             JOIN AttributeHierarchy h ON h.ColumnID = c.ID
             JOIN AttributeHierarchyStorage a ON a.AttributeHierarchyID = h.ID
             WHERE (cs.Statistics_HasNulls = 1 AND cs.Statistics_RowCount > 0 AND (d.IsNullable IS NOT 1
                     OR d.Type IS NOT 1 OR a.MaterializationType IS NOT 0
                     OR a.DistinctDataCount IS NOT d.LastId - 1))
                 OR (a.MaterializationType IN (0, 1) AND (c.Type = 3
                     OR a.SystemTableID NOT IN (SELECT ID FROM [Table] WHERE Name LIKE 'H$%')))
             LIMIT 1",
            [],
            |row| row.get(0),
        ).optional().map_err(|e| format!("[OBC458] No se pudieron validar las columnas con vacíos ({e})"))?;
        if let Some(column) = blank {
            return Err(format!("[OBC458] La columna {column} tiene una jerarquía de atributo que Desktop lee mal (vacíos sin materializar o sin tabla H$)"));
        }
    }
    // modelos sin las tablas de seguridad (esquemas antiguos) no tienen nada que validar
    if conn.prepare("SELECT 1 FROM Role, TablePermission, ColumnPermission, RoleMembership").is_err() {
        return Ok(());
    }
    let orphan: Option<i64> = conn.query_row(
        "SELECT p.ID FROM TablePermission p WHERE p.RoleID NOT IN (SELECT ID FROM Role) OR p.TableID NOT IN (SELECT ID FROM [Table])
         UNION ALL SELECT p.ID FROM ColumnPermission p WHERE p.TablePermissionID NOT IN (SELECT ID FROM TablePermission) OR p.ColumnID NOT IN (SELECT ID FROM [Column])
         UNION ALL SELECT p.ID FROM TablePermission p WHERE p.MetadataPermission IS NULL
         UNION ALL SELECT r.ID FROM Role r WHERE r.Name = '' OR r.ModelPermission NOT BETWEEN 1 AND 5
         LIMIT 1",
        [],
        |row| row.get(0),
    ).optional().map_err(|e| format!("[OBC454] No se pudieron validar los roles del modelo ({e})"))?;
    if orphan.is_some() {
        return Err("[OBC454] Los roles de seguridad del modelo tienen referencias o permisos no válidos".into());
    }
    let member: Option<i64> = conn.query_row("SELECT ID FROM RoleMembership LIMIT 1", [], |row| row.get(0))
        .optional().map_err(|e| format!("[OBC454] No se pudieron validar los miembros de los roles ({e})"))?;
    if member.is_some() {
        return Err("[OBC455] Power BI Desktop no abre un modelo con miembros en un rol de seguridad".into());
    }
    Ok(())
}

/// Comprueba el DataID inicial de los segmentos con nulos codificados solo con bit-packing.
#[cfg(feature = "datamodel")]
pub fn vertipaq_column(idfmeta: &[u8]) -> Result<(), String> {
    use crate::datamodel::vertipaq::{parse_idfmeta, XM_DATA_ID_NULL};

    let segments = parse_idfmeta(idfmeta).map_err(|e| format!("[OBC452] Metadatos de segmento VertiPaq no válidos ({e})"))?;
    for (index, segment) in segments.iter().enumerate() {
        if segment.has_nulls && segment.count_bit_packed == segment.records
            && segment.first_run_value != XM_DATA_ID_NULL as u32
        {
            return Err(format!("[OBC452] El segmento {} con nulos requiere el DataID inicial {XM_DATA_ID_NULL}", index + 1));
        }
    }
    Ok(())
}

/// Comprueba que los DataID del diccionario generado siguen el orden de sus valores.
#[cfg(feature = "datamodel")]
pub fn vertipaq_dictionary(bytes: &[u8], data_type: u32, lcid: u32) -> Result<(), String> {
    use crate::datamodel::{vertipaq::{parse_dictionary, Dict}, vertipaq_write::compare_text};

    let dict = parse_dictionary(bytes).map_err(|e| format!("[OBC453] Diccionario VertiPaq no válido ({e})"))?;
    let sorted = match dict {
        Dict::Long(v) => v.windows(2).all(|p| p[0] < p[1]),
        Dict::Real(v) => v.windows(2).all(|p| p[0].total_cmp(&p[1]).is_lt()),
        Dict::Str(v) if data_type == 17 => v.windows(2).all(|p| p[0] < p[1]),
        Dict::Str(v) => v.windows(2).all(|p| compare_text(&p[0], &p[1], lcid).is_lt()),
    };
    if !sorted {
        return Err("[OBC453] El diccionario VertiPaq debe estar ordenado por valor".into());
    }
    Ok(())
}

pub fn package_version<'a>(names: impl IntoIterator<Item = &'a str>, external_model: bool) -> String {
    let mut minor = if external_model { 29 } else { 28 };
    for name in names {
        let feature = match name.split('/').next().unwrap_or_default() {
            "UnappliedChanges" => 30,
            "DAXQueries" => 31,
            "TMDLScripts" => 33,
            _ if name.starts_with(DEFINITION) => 32,
            _ => 28,
        };
        minor = minor.max(feature);
    }
    format!("1.{minor}")
}

pub fn connections_version(value: &Value) -> u64 {
    let nonempty = |v: &Value| v.as_str().is_some_and(|s| !s.is_empty());
    let artifacts = value["RemoteArtifacts"].as_array().into_iter().flatten();
    let connections = value["Connections"].as_array().into_iter().flatten();
    let mut version = if artifacts.clone().next().is_some() { 3 } else { 1 };
    if nonempty(&value["OriginalWorkspaceObjectId"])
        || artifacts.chain(connections.clone()).any(|x| nonempty(&x["OriginalWorkspaceObjectId"]))
    {
        return 6;
    }
    for c in connections {
        let required = match c["ConnectionType"].as_str() {
            Some("pbiServiceLive") if !nonempty(&c["PbiServiceGroupId"]) => 2,
            Some("pbiServiceXmlaStyleLive") => 4,
            Some("atScaleDatabaseLive") => 5,
            _ => 1,
        };
        version = version.max(required);
    }
    version
}

pub(crate) fn connections(bytes: &[u8]) -> Result<Value, String> {
    let value = crate::decode_text(bytes)
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .ok_or("[OBC449] Connections no contiene un objeto JSON válido")?;
    if let Some(v) = value.get("Version") {
        match v.as_u64() {
            Some(0..=6) => {}
            Some(_) => return Err("[OBC449] Connections pertenece a una versión más nueva".into()),
            None => return Err("[OBC449] Connections tiene una versión no válida".into()),
        }
    }
    Ok(value)
}

pub fn package_bytes(bytes: &[u8]) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("[OBC440] Paquete ZIP dañado ({e})"))?;
    archive(&mut zip)
}

pub fn package_parts(parts: &[(String, Vec<u8>)]) -> Result<(), String> {
    let mut index = HashMap::new();
    for (name, bytes) in parts {
        if index.insert(name.as_str(), bytes.as_slice()).is_some() {
            return Err(format!("[OBC440] Parte duplicada: {name}"));
        }
    }
    validate(
        index.iter().map(|(&n, b)| (n, b.len() as u64)),
        |n, limit| {
            let b = index.get(n).copied().ok_or("[OBC440] Falta una parte del ZIP")?;
            if b.len() as u64 > limit {
                return Err(format!("[OBC445] Parte demasiado grande: {n}"));
            }
            Ok(Cow::Borrowed(b))
        },
    )
}

pub(crate) fn archive<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<(), String> {
    if zip.len() > MAX_ENTRIES {
        return Err("[OBC440] Demasiadas partes en el paquete".into());
    }
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| format!("[OBC440] Parte ZIP dañada ({e})"))?;
        if !f.is_dir() {
            let name = f.name().map_err(|e| format!("[OBC440] Nombre de parte ZIP no válido ({e})"))?;
            entries.push((name.into_owned(), f.size(), i));
        }
    }
    let mut left = 256 << 20;
    // ZIP busca por los bytes originales del nombre, que pueden estar en CP437.
    let indices: HashMap<_, _> = entries.iter().map(|(name, _, index)| (name.as_str(), *index)).collect();
    validate(entries.iter().map(|(n, size, _)| (n.as_str(), *size)), |n, limit| {
        let limit = limit.min(left);
        let index = *indices.get(n).ok_or_else(|| format!("[OBC440] Falta la parte {n}"))?;
        let f = zip.by_index(index).map_err(|e| format!("[OBC440] No se puede leer {n} ({e})"))?;
        let mut b = Vec::new();
        f.take(limit + 1).read_to_end(&mut b).map_err(|e| format!("[OBC440] Parte dañada: {n} ({e})"))?;
        if b.len() as u64 > limit {
            return Err(format!("[OBC445] Parte o paquete demasiado grande: {n}"));
        }
        left -= b.len() as u64;
        Ok(Cow::Owned(b))
    })
}

fn validate<'a, 'b>(
    entries: impl IntoIterator<Item = (&'a str, u64)>,
    mut read: impl FnMut(&str, u64) -> Result<Cow<'b, [u8]>, String>,
) -> Result<(), String> {
    let mut parts = HashSet::new();
    let mut folded = HashSet::new();
    for (name, size) in entries {
        if name.contains(['\\', ':']) || name.split('/').any(|c| matches!(c, "" | "." | "..")) {
            return Err(format!("[OBC440] Nombre de parte ZIP no válido: {name}"));
        }
        if !folded.insert(name.to_ascii_lowercase()) {
            return Err(format!("[OBC440] Parte duplicada: {name}"));
        }
        parts.insert(name);
        if name == "docProps/custom.xml" && size > MAX_CUSTOM_XML {
            return Err("[OBC445] docProps/custom.xml supera los 2 MiB".into());
        }
    }
    if parts.len() > MAX_ENTRIES {
        return Err("[OBC440] Demasiadas partes en el paquete".into());
    }
    if !parts.contains("Version") {
        return Err("[OBC441] Falta la parte obligatoria Version".into());
    }
    let bytes = read("Version", 64)?;
    let text = crate::decode_text(&bytes);
    let version = text.as_deref().unwrap_or_default();
    let tuple = version.split_once('.').and_then(|(major, minor)| Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?)));
    match tuple {
        Some((major, minor)) if version == format!("{major}.{minor}") => match (major, minor) {
            (0, 1) | (1, 0..=36) => {}
            v if v > (1, 36) => return Err(format!("[OBC443] El archivo es de una versión más nueva ({version})")),
            _ => return Err("[OBC442] Version no contiene un número de versión válido".into()),
        },
        _ => return Err("[OBC442] Version no contiene un número de versión válido".into()),
    }
    if parts.contains("DataModel") && parts.contains("DataModelSchema") {
        return Err("[OBC444] El paquete contiene DataModel y DataModelSchema a la vez".into());
    }
    let has_pbir = parts.iter().any(|n| n.starts_with(DEFINITION));
    if has_pbir && parts.contains("Report/Layout") {
        return Err("[OBC444] El paquete contiene Report/Layout y Report/definition a la vez".into());
    }
    if !parts.contains(CONTENT_TYPES) {
        return Err("[OBC446] Falta [Content_Types].xml del paquete OPC".into());
    }
    let types = read(CONTENT_TYPES, MAX_XML)?;
    validate_xml(CONTENT_TYPES, &types)?;
    if !is_legacy_version(version) {
        let text = crate::decode_text(&types).ok_or("[OBC446] No se puede leer [Content_Types].xml")?;
        let doc = roxmltree::Document::parse(&text).map_err(|e| format!("[OBC446] XML OPC no válido ({e})"))?;
        for &name in parts.iter().filter(|n| is_settings_part(n)) {
            let path = format!("/{name}");
            let json_mime = doc.root_element().children().any(|node| {
                node.attribute("PartName").is_some_and(|part| part.eq_ignore_ascii_case(&path))
                    && node.attribute("ContentType") == Some("application/json")
            });
            if !json_mime || !is_json_object(&read(name, MAX_JSON)?) {
                return Err(format!("[OBC457] Version {version} requiere {name} en JSON con ContentType application/json"));
            }
        }
    }
    for &name in &parts {
        let limit = if name == "docProps/custom.xml" {
            MAX_CUSTOM_XML
        } else if name.ends_with(".rels") && name.split('/').any(|c| c == "_rels") {
            MAX_XML
        } else {
            continue;
        };
        validate_xml(name, &read(name, limit)?)?;
    }
    if parts.contains("Connections") {
        connections(&read("Connections", MAX_JSON)?)?;
    }
    if has_pbir {
        validate_pbir(&parts, |n| {
            serde_json::from_slice(&read(n, MAX_JSON)?).map_err(|e| format!("[OBC447] PBIR JSON inválido en {n} ({e})"))
        })?;
    }
    Ok(())
}

fn validate_xml(name: &str, bytes: &[u8]) -> Result<(), String> {
    let error = || format!("[OBC446] XML OPC no válido en {name}");
    let text = crate::decode_text(bytes).ok_or_else(error)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| format!("{} ({e})", error()))?;
    let root = doc.root_element();
    let (tag, ns) = match name {
        CONTENT_TYPES => ("Types", "http://schemas.openxmlformats.org/package/2006/content-types"),
        "docProps/custom.xml" => return Ok(()),
        _ => ("Relationships", "http://schemas.openxmlformats.org/package/2006/relationships"),
    };
    if root.tag_name().name() != tag || root.tag_name().namespace() != Some(ns) {
        return Err(error());
    }
    let mut keys = HashSet::new();
    for child in root.children().filter(roxmltree::Node::is_element) {
        let kind = child.tag_name().name();
        let key = match (tag, kind) {
            ("Types", "Default") if child.attribute("ContentType").is_some() => child.attribute("Extension"),
            ("Types", "Override") if child.attribute("ContentType").is_some() => child.attribute("PartName").filter(|s| s.starts_with('/') && s.len() > 1),
            ("Relationships", "Relationship") if child.attribute("Target").is_some() && child.attribute("Type").is_some() => child.attribute("Id"),
            _ => None,
        };
        if child.tag_name().namespace() != Some(ns)
            || child.children().any(|n| n.is_element() || n.text().is_some_and(|s| n.is_text() && !s.trim().is_empty()))
            || !key.is_some_and(|k| !k.is_empty() && keys.insert((kind, k.to_ascii_lowercase())))
        {
            return Err(error());
        }
    }
    if root.children().any(|n| n.is_text() && n.text().is_some_and(|s| !s.trim().is_empty())) {
        return Err(error());
    }
    Ok(())
}

fn validate_pbir(parts: &HashSet<&str>, mut read: impl FnMut(&str) -> Result<Value, String>) -> Result<(), String> {
    static NAME: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\A[\w-]+\z").ok());
    let valid = |s: &str| NAME.as_ref().is_some_and(|re| re.is_match(s));
    let bad_name = |n: &str| format!("[OBC447] Nombre PBIR ausente, inválido o duplicado en {n}");
    let too_many = |n: &str| format!("[OBC448] PBIR supera el límite de 1000 {n}");
    let mut pages = HashSet::new();
    let mut visuals = HashMap::<&str, HashSet<String>>::new();
    for &n in parts {
        let Some(path) = n.strip_prefix("Report/definition/pages/") else { continue };
        let route: Vec<_> = path.split('/').collect();
        let (page, visual) = match route.as_slice() {
            [page, "page.json"] => (*page, None),
            [page, "visuals", visual, "visual.json"] => (*page, Some(*visual)),
            _ => continue,
        };
        let json = read(n)?;
        let folder = visual.unwrap_or(page);
        let Some(name) = json["name"].as_str().filter(|name| valid(name) && valid(folder) && valid(page)) else {
            return Err(bad_name(n));
        };
        let names = if visual.is_some() { visuals.entry(page).or_default() } else { &mut pages };
        if !names.insert(name.to_owned()) {
            return Err(bad_name(n));
        }
        if names.len() > LIMIT {
            return Err(too_many(if visual.is_some() { "visuales por página" } else { "páginas" }));
        }
        if visual.is_none() && json.get("pageBinding").is_some()
            && !json["pageBinding"]["name"].as_str().is_some_and(valid)
        {
            return Err(bad_name(n));
        }
    }
    let report = "Report/definition/report.json";
    if parts.contains(report)
        && read(report)?["resourcePackages"].as_array().is_some_and(|p| p.len() > LIMIT)
    {
        return Err(too_many("paquetes de recursos"));
    }
    let order = "Report/definition/pages/pages.json";
    if parts.contains(order) {
        let doc = read(order)?;
        if let Some(list) = doc["pageOrder"].as_array() {
            if list.len() > LIMIT {
                return Err(too_many("páginas"));
            }
            let mut seen = HashSet::new();
            if list.iter().any(|v| !v.as_str().is_some_and(|n| valid(n) && seen.insert(n))) {
                return Err(bad_name(order));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod role_rule {
    #[test]
    fn orphan_role_permissions_are_rejected() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("datamodel/schema_ddl.sql")).unwrap();
        assert!(super::metadata(&c).is_ok());
        c.execute_batch("INSERT INTO TablePermission(ID, RoleID, TableID) VALUES(1, 9, 9)").unwrap();
        assert!(super::metadata(&c).unwrap_err().contains("OBC454"));
    }

    #[test]
    fn unlinked_kpi_and_format_string_are_rejected() {
        for sql in ["INSERT INTO KPI(ID, MeasureID) VALUES(1, 9)", "INSERT INTO FormatStringDefinition(ID, ObjectID, ObjectType, Expression) VALUES(1, 9, 8, 'x')"] {
            let c = rusqlite::Connection::open_in_memory().unwrap();
            c.execute_batch(include_str!("datamodel/schema_ddl.sql")).unwrap();
            c.execute_batch(sql).unwrap();
            assert!(super::metadata(&c).unwrap_err().contains("OBC456"), "{sql}");
        }
    }

    #[test]
    fn role_members_are_rejected() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("datamodel/schema_ddl.sql")).unwrap();
        c.execute_batch("INSERT INTO Role(ID, Name, ModelPermission) VALUES(1,'R',2); INSERT INTO RoleMembership(ID, RoleID, MemberName) VALUES(2,1,'ana@contoso.com')").unwrap();
        assert!(super::metadata(&c).unwrap_err().contains("OBC455"));
    }

    /// Desktop escribe 0 en un permiso de tabla sin OLS, nunca NULL (R109).
    #[test]
    fn table_permission_without_metadata_permission_is_rejected() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("datamodel/schema_ddl.sql")).unwrap();
        c.execute_batch("INSERT INTO [Table](ID, Name) VALUES(1,'T'); INSERT INTO Role(ID, Name, ModelPermission) VALUES(2,'R',2); INSERT INTO TablePermission(ID, RoleID, TableID, MetadataPermission) VALUES(3,2,1,0)").unwrap();
        assert!(super::metadata(&c).is_ok());
        c.execute_batch("UPDATE TablePermission SET MetadataPermission = NULL").unwrap();
        assert!(super::metadata(&c).unwrap_err().contains("OBC454"));
    }
}

#[cfg(all(test, feature = "datamodel"))]
#[test]
fn obc458_nombra_la_columna_inferida_con_vacios() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE [Table](ID, Name, SystemFlags); CREATE TABLE Partition(TableID, Name, Type, SystemFlags);
        CREATE TABLE [Column](ID, TableID, ExplicitName, InferredName, SystemFlags, Type);
        CREATE TABLE ColumnStorage(ColumnID, DictionaryStorageID, Statistics_HasNulls, Statistics_DistinctStates, Statistics_RowCount);
        CREATE TABLE DictionaryStorage(ID, Type, LastId, IsNullable); CREATE TABLE AttributeHierarchy(ID, ColumnID);
        CREATE TABLE AttributeHierarchyStorage(AttributeHierarchyID, DistinctDataCount, MaterializationType, SystemTableID);
        INSERT INTO [Column] VALUES(1,1,NULL,'Total',0,1); INSERT INTO ColumnStorage VALUES(1,1,1,1,1);
        INSERT INTO DictionaryStorage VALUES(1,1,3,0); INSERT INTO AttributeHierarchy VALUES(1,1);
        INSERT INTO AttributeHierarchyStorage VALUES(1,2,3,0);").unwrap();
    assert!(metadata(&c).unwrap_err().contains("La columna Total"));
    // materializada sin tabla H$ tampoco vale; con ella, si
    c.execute_batch("UPDATE DictionaryStorage SET IsNullable = 1; UPDATE AttributeHierarchyStorage SET MaterializationType = 0, SystemTableID = 9;").unwrap();
    assert!(metadata(&c).is_err());
    c.execute_batch("INSERT INTO [Table] VALUES(9,'H$T$Total',1)").unwrap();
    metadata(&c).unwrap();
    c.execute_batch("UPDATE DictionaryStorage SET Type = 2").unwrap();
    assert!(metadata(&c).is_err(), "por valor materializada necesita .hidx");
    c.execute_batch("UPDATE DictionaryStorage SET Type = 1").unwrap();
    c.execute_batch("UPDATE [Column] SET Type = 3").unwrap();
    assert!(metadata(&c).is_err(), "RowNumber nunca materializado");
}
