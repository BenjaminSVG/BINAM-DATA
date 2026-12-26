//! Escritor de modelo: tablas con datos -> ABF (metadata.sqlitedb + almacenes VertiPaq) -> parte `DataModel`.
//! Disposicion de filas y archivos copiada de lo medido en muestras de Desktop (notes/37 secciones 5, 6, 10). Lo verificado:
//! lectura por el lector propio y por pbixray (ida y vuelta de valores). **Sin verificar con Desktop** (peticiones D2-D4).

use super::abf_write::{filetime_now, AbfBuilder};
use super::vertipaq_write::{encode_column_with_locale, EncodedColumn};
use super::{DmError, TableData};
use rusqlite::{params_from_iter, types::Value as Sv, Connection};
use std::collections::HashMap;

mod relationship_index;

/// Formatos experimentales del almacenamiento de relaciones importadas.
#[derive(Clone, Copy, Debug, Default)]
pub enum RelationshipStorage {
    /// Conserva la escritura anterior cuando un llamador proporciona relaciones.
    Legacy,
    /// Solo metadatos lógicos. Permite probar si Desktop reconstruye el índice.
    Logical,
    /// Tabla R$ e índice con las estadísticas de la muestra D3d.
    #[default]
    Materialized,
    /// Tabla R$ e índice con las estadísticas de muestras anteriores de Desktop.
    MaterializedWithStatistics,
}

static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const DDL: &str = include_str!("schema_ddl.sql");
pub const PARTITION_FALLBACKS_ANNOTATION: &str = "OpenBI.PartitionFallbacks";

#[derive(Default, Clone)]
pub struct WriteOptions {
    /// Expresion M de la particion de cada tabla (por nombre). Si falta, `#table` con las columnas y sin filas.
    pub m_expressions: HashMap<String, String>,
    /// GUID de la base de datos (si falta, uno derivado de la hora).
    pub db_guid: Option<String>,
    /// Medidas del modelo (se escriben en `Measure`; no tienen almacenamiento).
    pub measures: Vec<MeasureDef>,
    pub functions: Vec<serde_json::Value>,
    pub function_compatibility: Option<i64>,
    /// KPI por nombre de medida (objeto TMSL `kpi`).
    pub kpis: Vec<(String, serde_json::Value)>,
    /// DAX del formato dinamico por nombre de medida.
    pub format_strings: Vec<(String, String)>,
    /// Relaciones (muchos a uno: `from` es el lado muchos).
    pub relationships: Vec<RelDef>,
    /// Posiciones de las relaciones uno a uno en relationships.
    pub one_to_one: std::collections::HashSet<usize>,
    pub relationship_storage: RelationshipStorage,
    /// Formato de columna: (tabla, columna) -> cadena de formato.
    pub column_formats: HashMap<(String, String), String>,
    /// Anotaciones de modelo (nombre, valor): metadatos TOM estandar que Desktop conserva y Binam Data usa para su `DataModelSchema`.
    pub annotations: Vec<(String, String)>,
    /// Cultura del modelo (p. ej. `es-PY`); si falta, `en-US`. Se escribe en `Model.Culture`, `SourceQueryCulture`, `Culture.Name` y el `Locale` de las columnas.
    pub culture: Option<String>,
    pub source_query_culture: Option<String>,
    /// Requested TOM Partition.Mode by table. External modes use Import for the stored snapshot.
    pub partition_modes: HashMap<String, i64>,
    /// Expresion DAX de la particion de cada tabla calculada (`Partition.Type = 2`).
    pub calc_tables: HashMap<String, String>,
    /// Propiedades extra de columna por (tabla, columna): tipo TOM, expresion DAX, ordenacion, ocultacion y demas campos de `Column`.
    pub column_meta: HashMap<(String, String), ColumnMetaW>,
    /// Propiedades extra de tabla: ocultacion, flags de sistema, descripcion y categoria.
    /// Desktop 2.160 exige que una tabla con `ShowAsVariationsOnly` sea destino de una variacion.
    pub table_meta: HashMap<String, TableMetaW>,
    /// Jerarquias (`Hierarchy`/`Level`/`HierarchyStorage`). Desktop 2.160 rechaza estas filas
    /// sin el almacenamiento U$ de la jerarquia, por lo que la exportacion normal no las solicita.
    pub hierarchies: Vec<HierarchyW>,
    /// Variaciones (`Variation`): columna -> jerarquia por defecto (p. ej. fecha -> «Date Hierarchy»).
    pub variations: Vec<VariationW>,
    /// Parametros y consultas compartidas de M (`Expression`).
    pub expressions: Vec<ExpressionW>,
    /// Roles de seguridad de filas (`Role` + `TablePermission`).
    pub roles: Vec<RoleW>,
    /// Anotaciones originales de objetos (R104); las que apuntan a un objeto que ya no existe se descartan.
    pub object_annotations: Vec<super::model_read::ObjectAnnotation>,
    /// Cardinalidad (from, to) por posicion en `relationships` (2 = muchos, 1 = uno). Sin entrada: (2,1) o (1,1) si `one_to_one`.
    pub rel_cardinality: HashMap<usize, (i64, i64)>,
    /// `Relationship.RelyOnReferentialIntegrity` por posicion en `relationships`.
    pub rel_rely_on_ri: std::collections::HashSet<usize>,
    pub rel_join_on_date: std::collections::HashSet<usize>,
    pub rel_security_both: std::collections::HashSet<usize>,
    /// Perfil del almacen columnar: 0 = disposicion historica; 1 = la medida en los `.pbix` de Desktop
    /// (`.idf` RLE+bit-packed con estadisticas reales y metadata coherente); 2 = solo el `.idf`/`.idfmeta`;
    /// 3 = solo la metadata de `metadata.sqlitedb` (DictionaryStorage/ColumnStorage/AttributeHierarchyStorage).
    /// La exportacion normal usa 0. Los perfiles 1 a 3 siguen siendo experimentales.
    pub storage_profile: u8,
    /// Desactiva el enriquecimiento automatico desde la anotacion `OpenBI.Schema` (`tmsl_enrich`): sin el, solo se escribe lo que
    /// el llamador puso en estas opciones. Por omision (false) se conservan propiedades de columna, ocultos, calculadas, ordenacion,
    /// jerarquias con su almacenamiento U$, variaciones de fecha automatica y roles.
    pub no_auto_enrich: bool,
    /// Grupos del enriquecimiento (`tmsl_enrich::G_*`); `None` = `tmsl_enrich::DEFAULT_GROUPS` (solo lo medido en Desktop).
    pub enrich_groups: Option<u32>,
    /// `Role.ModelPermission` de los roles traducidos del TMSL (sin muestra medida; variantes de medicion).
    pub role_model_permission: i64,
    /// Relaciones con extremos de tipos distintos: escribirlas como logicas (sin tabla R$) en vez de omitirlas. Sin medir en Desktop.
    pub logical_relationship_fallback: bool,
}

/// Propiedades de una columna del TOM al escribir (campos de `Column` que el modelo de datos de Binam Data no lleva en `ColumnData`).
#[derive(Clone, Debug, Default)]
pub struct ColumnMetaW {
    /// `Column.Type`: 1 datos (defecto), 2 calculada (DAX en `expression`), 4 columna de tabla calculada.
    pub column_type: u32,
    /// Expresion DAX de una columna calculada (`Type = 2`).
    pub expression: Option<String>,
    /// `Column.IsHidden`.
    pub hidden: bool,
    /// `Column.SortByColumnID`: nombre de la columna de la misma tabla que ordena a esta.
    pub sort_by: Option<String>,
    /// `Column.FormatString` (alternativa a `WriteOptions::column_formats`).
    pub format: Option<String>,
    pub description: Option<String>,
    /// `Column.DisplayFolder`.
    pub folder: Option<String>,
    pub data_category: Option<String>,
    /// `Column.SummarizeBy` explicito (codigo TOM; `None` = el valor por defecto del escritor).
    pub summarize_by: Option<i64>,
    pub is_key: bool,
    pub display_ordinal: Option<i64>,
    /// `Column.SystemFlags` (0 normal, 2 tablas de fecha automatica/calculadas). `None` = el de su tabla.
    pub system_flags: Option<i64>,
}

/// Propiedades de una tabla del TOM al escribir.
#[derive(Clone, Debug, Default)]
pub struct TableMetaW {
    pub hidden: bool,
    pub description: Option<String>,
    pub data_category: Option<String>,
    /// `Table.SystemFlags`: 0 normal, 1 tabla de sistema (R$/H$/U$), 2 fecha automatica o tabla calculada.
    pub system_flags: i64,
    pub system_managed: bool,
    pub show_as_variations_only: bool,
    pub is_private: bool,
}

/// Jerarquia del modelo (`Hierarchy` + `HierarchyStorage` + `Level`).
#[derive(Clone, Debug)]
pub struct HierarchyW {
    pub table: String,
    pub name: String,
    pub hidden: bool,
    /// (ordinal, nombre del nivel, nombre de la columna del nivel en la tabla)
    pub levels: Vec<(i64, String, String)>,
    /// `HierarchyStorage.StructureType` (1 plantilla de fecha, 2 tabla de fecha local; medido en Desktop).
    pub structure_type: i64,
}

/// Variacion (`Variation`): la columna toma por defecto la jerarquia indicada de otra tabla (p. ej. `DimDate.Date` -> «Date Hierarchy»).
#[derive(Clone, Debug)]
pub struct VariationW {
    pub table: String,
    pub column: String,
    pub name: String,
    pub hierarchy_table: String,
    pub hierarchy: String,
    /// Extremo «from» (tabla, columna) de la relacion a la que apunta `RelationshipID`; `None` = buscar por (table, column) o 0.
    pub relationship: Option<(String, String)>,
}

/// Parametro o consulta compartida de M (`Expression`).
#[derive(Clone, Debug, Default)]
pub struct ExpressionW {
    pub name: String,
    pub description: Option<String>,
    /// `Expression.Kind` (0 en las muestras medidas).
    pub kind: i64,
    pub expression: String,
    pub m_attributes: Option<String>,
}

/// Permiso de tabla de un rol (`TablePermission`).
#[derive(Clone, Debug, Default)]
pub struct RolePermW {
    pub table: String,
    pub filter: Option<String>,
    /// `TablePermission.State` (1 en los ficheros reales).
    pub state: i64,
    /// `TablePermission.MetadataPermission` (`None` = heredado; se escribe 0, como Desktop).
    pub metadata_permission: Option<i64>,
    pub column_permissions: Vec<(String, i64)>,
}

/// Rol de seguridad de filas (`Role` + sus `TablePermission`).
#[derive(Clone, Debug, Default)]
pub struct RoleW {
    pub name: String,
    pub description: Option<String>,
    /// `Role.ModelPermission` (sin muestra medida; 0 por defecto).
    pub model_permission: i64,
    pub permissions: Vec<RolePermW>,
    pub members: Vec<RoleMemberW>,
}

/// Miembro de un rol (`RoleMembership`).
#[derive(Debug, Clone, Default)]
pub struct RoleMemberW {
    pub name: Option<String>,
    pub id: Option<String>,
    pub identity_provider: Option<String>,
    /// TOM `RoleMemberType`: 1 auto, 2 usuario, 3 grupo.
    pub member_type: i64,
}

/// LCID de Windows de las culturas habituales (las demas usan 1033, pero conservan su nombre de cultura).
pub fn lcid_of(culture: &str) -> i64 {
    match culture.trim().to_ascii_lowercase().as_str() {
        "en-us" | "en" => 1033,
        "en-gb" => 2057,
        "en-au" => 3081,
        "en-ca" => 4105,
        "es-es" | "es" => 3082,
        "es-mx" => 2058,
        "es-ar" => 11274,
        "es-py" => 15370,
        "es-cl" => 13322,
        "es-co" => 9226,
        "es-pe" => 10250,
        "es-uy" => 14346,
        "es-ve" => 8202,
        "es-bo" => 16394,
        "es-ec" => 12298,
        "pt-br" => 1046,
        "pt-pt" => 2070,
        "fr-fr" | "fr" => 1036,
        "de-de" | "de" => 1031,
        "it-it" | "it" => 1040,
        "nl-nl" | "nl" => 1043,
        "ja-jp" | "ja" => 1041,
        "zh-cn" => 2052,
        "ru-ru" | "ru" => 1049,
        _ => 1033,
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeasureDef {
    pub table: String,
    pub name: String,
    pub expression: String,
    pub format: Option<String>,
    pub data_type: Option<i64>,
    pub description: Option<String>,
    pub hidden: bool,
    pub folder: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RelDef {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub active: bool,
    /// Filtro cruzado en ambas direcciones.
    pub both: bool,
}

/// Relación omitida antes de escribir los metadatos.
#[derive(Debug)]
pub struct OmittedRelationship {
    pub position: usize,
    pub reason: DmError,
}

struct PreparedRelationship {
    position: usize,
    definition: RelDef,
    index: Vec<u32>,
    /// Alguna clave del lado muchos (o vacio) no tiene pareja.
    violations: bool,
    target_rows: u32,
    one_to_one: bool,
    from_card: i64,
    to_card: i64,
    /// Sin indice R$ (metadatos logicos): extremos que el indice materializado no soporta.
    force_logical: bool,
}

fn prepare_relationship(tables: &[TableData], position: usize, rel: &RelDef, opts: &WriteOptions) -> Result<PreparedRelationship, DmError> {
    let endpoint = |table: &str, column: &str| {
        tables.iter().find(|t| t.name.eq_ignore_ascii_case(table)).and_then(|t| {
            t.columns.iter().find(|c| c.name.eq_ignore_ascii_case(column)).map(|c| (t, c))
        }).ok_or_else(|| DmError::Format(format!("falta la columna {table}[{column}]")))
    };
    let (ft, from) = endpoint(&rel.from_table, &rel.from_column)?;
    let (tt, to) = endpoint(&rel.to_table, &rel.to_column)?;
    let (from_card, to_card) = opts.rel_cardinality.get(&position).copied().unwrap_or((if opts.one_to_one.contains(&position) { 1 } else { 2 }, 1));
    let one_to_one = opts.one_to_one.contains(&position) || (from_card == 1 && to_card == 1);
    // el indice R$ solo se materializa para muchos->uno y uno->uno; el resto queda como metadatos logicos
    let mut force_logical = false;
    let mut violations = false;
    let index = match opts.relationship_storage {
        RelationshipStorage::Materialized | RelationshipStorage::MaterializedWithStatistics
            if matches!((from_card, to_card), (2, 1) | (1, 1)) =>
        {
            match relationship_index::build(from, to, one_to_one, lcid_of(opts.culture.as_deref().unwrap_or("en-US")) as u32) {
                // R161: el indice va por valor distinto del lado muchos y se escribe en un solo segmento
                Ok((index, _)) if index.len() > super::vertipaq_write::SEGMENT_ROWS => return Err(DmError::Unsupported("más de 8 millones de claves distintas en el lado muchos")),
                Ok((index, broken)) => {
                    violations = broken;
                    index
                }
                // extremos de tipos distintos (texto/entero/decimal): sin indice R$ se puede escribir la relacion logica (opt-in, sin medir)
                Err(DmError::Unsupported(_)) if opts.logical_relationship_fallback => {
                    force_logical = true;
                    Vec::new()
                }
                Err(e) => return Err(e),
            }
        }
        _ => Vec::new(),
    };
    let definition = RelDef {
        from_table: ft.name.clone(),
        from_column: from.name.clone(),
        to_table: tt.name.clone(),
        to_column: to.name.clone(),
        ..rel.clone()
    };
    Ok(PreparedRelationship { position, definition, index, violations, target_rows: to.values.len() as u32, one_to_one, from_card, to_card, force_logical })
}

struct Ids(i64);
impl Ids {
    fn next(&mut self) -> i64 {
        self.0 += 1;
        self.0
    }
}

fn sq(e: rusqlite::Error) -> DmError {
    DmError::Sqlite(e.to_string())
}

fn ins(c: &Connection, table: &str, kv: Vec<(&str, Sv)>) -> Result<(), DmError> {
    let cols: Vec<String> = kv.iter().map(|(k, _)| format!("[{k}]")).collect();
    let qs = vec!["?"; kv.len()].join(",");
    c.execute(&format!("INSERT INTO [{table}] ({}) VALUES ({qs})", cols.join(",")), params_from_iter(kv.into_iter().map(|(_, v)| v))).map_err(sq)?;
    Ok(())
}
fn i(v: i64) -> Sv {
    Sv::Integer(v)
}
fn t(s: &str) -> Sv {
    Sv::Text(s.to_string())
}
fn r(v: f64) -> Sv {
    Sv::Real(v)
}

/// Tipo de dato de una medida segun su formato (aproximacion: moneda -> 10, entero -> 6, resto -> 8).
fn measure_type(f: &Option<String>) -> i64 {
    match f.as_deref() {
        Some(x) if x.contains('$') => 10,
        Some("0") | Some("#,0") | Some("#,##0") => 6,
        _ => 8,
    }
}

fn storage_name(s: &str) -> String {
    // Desktop replaces the slash in logical names such as "Country/Region".
    s.replace(['-', '/', '\\', ':', '*', '?', '"', '<', '>', '|'], " ")
}

/// Nombre de almacenamiento medido en Desktop: tambien convierte '_' en ' ' (p. ej. `_Measures` -> ` Measures`).
fn desktop_storage_name(s: &str) -> String {
    storage_name(s).replace('_', " ")
}

fn m_type(dt: u32) -> &'static str {
    match dt {
        6 => "Int64.Type",
        8 => "number",
        9 => "datetime",
        10 => "Currency.Type",
        11 => "logical",
        _ => "text",
    }
}

fn default_m(tb: &TableData) -> String {
    let cols: Vec<String> = tb.columns.iter().map(|c| format!("#\"{}\" = {}", c.name.replace('"', "\"\""), m_type(c.data_type))).collect();
    format!("let\n    Source = #table(type table [{}], {{}})\nin\n    Source", cols.join(", "))
}

/// Construye el ABF sin comprimir de un modelo con las tablas dadas.
pub fn write_abf(tables: &[TableData], opts: &WriteOptions) -> Result<Vec<u8>, DmError> {
    write_abf_with_report(tables, opts).map(|(abf, _)| abf)
}

fn write_abf_with_report(tables: &[TableData], opts: &WriteOptions) -> Result<(Vec<u8>, Vec<OmittedRelationship>), DmError> {
    let enriched;
    let opts = if opts.no_auto_enrich {
        opts
    } else {
        enriched = super::tmsl_enrich::enriched(opts, tables);
        &enriched
    };
    let mut prepared = Vec::new();
    let mut omitted = Vec::new();
    for (position, rel) in opts.relationships.iter().enumerate() {
        match prepare_relationship(tables, position, rel, opts) {
            Ok(rel) => prepared.push(rel),
            Err(reason) => omitted.push(OmittedRelationship { position, reason }),
        }
    }
    let now = filetime_now();
    let db_guid = opts.db_guid.clone().unwrap_or_else(|| format!("{:08x}-0b1c-4d2e-9f3a-{:012x}", (now >> 8) as u32, now & 0xFFFF_FFFF_FFFF));
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let path = std::env::temp_dir().join(format!("binam_wmeta_{}_{}_{}.sqlitedb", std::process::id(), now, SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).map_err(sq)?;
    conn.execute_batch(DDL).map_err(sq)?;
    let res = fill(&conn, tables, opts, &prepared, now as i64, &mut files)
        .and_then(|_| crate::validate::metadata(&conn).map_err(DmError::Format));
    drop(conn);
    let sqlite = std::fs::read(&path).map_err(|e| DmError::Sqlite(e.to_string()));
    let _ = std::fs::remove_file(&path);
    let maxid = res?;
    let sqlite = sqlite?;
    let _ = maxid;
    files.push(("metadata.sqlitedb".into(), sqlite));
    let b = AbfBuilder {
        root: format!("\\\\?\\C:\\OpenBI\\AnalysisServicesWorkspace\\Data\\{db_guid}.2.db"),
        db_name: db_guid.clone(),
        object_id: "5ECFA67F-B672-40A8-9B13-90AB0422DD48".into(),
        backup_object_id: "66F347F5-95D8-11F1-B057-381868B427D7".into(),
        timestamp: now,
        object_version: 3,
        persist_location: 2,
        files,
        head_files: vec![
            (format!("{db_guid}.3.db.xml"), {
                let minimum = if opts.functions.is_empty() { 1606 } else { 1702 };
                db_xml_at_level(&db_guid, opts.function_compatibility.unwrap_or(minimum).max(minimum)).into_bytes()
            }),
            (format!("{db_guid}.2.db\\2.CryptKey.bin"), crypt_key(now)),
        ],
    };
    Ok((b.build(), omitted))
}

/// `CryptKey.bin`: 144 bytes. Estructura medida en 6 archivos de Desktop: GUID constante, 6 u32 + 0xFFFFFFFF + 0, cabecera de blob de clave
/// (01 02 00 00 | 03 66 00 00 | 00 a4 00 00), 62 bytes variables por archivo (clave cifrada, ligada a la maquina que lo creo), 02 00.. y el
/// mismo GUID. Medido: bytes aleatorios dan "Invalid cryptographic key"; con la estructura y 62 bytes aleatorios, error del sistema
/// 0x80090009 (NTE_BAD_KEY): Desktop importa la clave de verdad. Una clave de otra maquina SI se acepta. El blob procede de un informe
/// en blanco creado con Desktop en un equipo del proyecto (no protege nada: el ABF no se cifra, `EncryptionFlag=false`).
pub fn crypt_key(_seed: u64) -> Vec<u8> {
    const KEY: [u8; 144] = [0x98,0xbc,0x21,0x5d,0x2d,0x8d,0xe6,0x4e,0xa8,0xe5,0xd0,0x38,0xaa,0xc9,0x44,0x41,0x04,0x00,0x00,0x00,0x30,0x00,0x00,0x00,0x50,0x00,0x00,0x00,0x10,0x00,0x00,0x00,0x01,0x00,0x00,0x00,0x07,0x00,0x00,0x00,0xff,0xff,0xff,0xff,0x00,0x00,0x00,0x00,0x01,0x02,0x00,0x00,0x03,0x66,0x00,0x00,0x00,0xa4,0x00,0x00,0xbf,0xda,0xcb,0xd6,0x2a,0x9b,0xc1,0x46,0x62,0xf2,0x92,0x19,0x0e,0x7c,0x43,0xa4,0xdf,0x7f,0xfd,0x4c,0x3e,0xce,0x70,0x3e,0x00,0xc9,0x03,0x2b,0x52,0xd2,0xbf,0x0c,0xd8,0xb7,0x8d,0xab,0x2f,0x21,0x3d,0xb7,0x12,0x27,0xfa,0xfe,0xd2,0x7c,0xb3,0xd3,0x7e,0x9d,0x9e,0x5f,0xdc,0x79,0xe7,0x5b,0xb0,0x8c,0x0e,0x47,0xd0,0xe8,0x02,0x00,0x00,0x00,0x00,0x00,0x98,0xbc,0x21,0x5d,0x2d,0x8d,0xe6,0x4e,0xa8,0xe5,0xd0,0x38,0xaa,0xc9,0x44,0x41];
    KEY.to_vec()
}

pub fn db_xml(guid: &str) -> String {
    db_xml_at_level(guid, 1606)
}

fn db_xml_at_level(guid: &str, compatibility: i64) -> String {
    // Espacios de nombres y orden de elementos copiados de la `db.xml` de las muestras (Desktop exige declarar `ddl500_500`, etc.).
    let ts = "2026-01-01T00:00:00.00";
    format!(
        "<Load xmlns=\"http://schemas.microsoft.com/analysisservices/2003/engine\" xmlns:ddl2=\"http://schemas.microsoft.com/analysisservices/2003/engine/2\" xmlns:ddl2_2=\"http://schemas.microsoft.com/analysisservices/2003/engine/2/2\" xmlns:ddl100=\"http://schemas.microsoft.com/analysisservices/2008/engine/100\" xmlns:ddl100_100=\"http://schemas.microsoft.com/analysisservices/2008/engine/100/100\" xmlns:ddl200=\"http://schemas.microsoft.com/analysisservices/2010/engine/200\" xmlns:ddl200_200=\"http://schemas.microsoft.com/analysisservices/2010/engine/200/200\" xmlns:ddl300=\"http://schemas.microsoft.com/analysisservices/2011/engine/300\" xmlns:ddl300_300=\"http://schemas.microsoft.com/analysisservices/2011/engine/300/300\" xmlns:ddl400=\"http://schemas.microsoft.com/analysisservices/2012/engine/400\" xmlns:ddl400_400=\"http://schemas.microsoft.com/analysisservices/2012/engine/400/400\" xmlns:ddl410=\"http://schemas.microsoft.com/analysisservices/2012/engine/410\" xmlns:ddl410_410=\"http://schemas.microsoft.com/analysisservices/2012/engine/410/410\" xmlns:ddl500=\"http://schemas.microsoft.com/analysisservices/2013/engine/500\" xmlns:ddl500_500=\"http://schemas.microsoft.com/analysisservices/2013/engine/500/500\" xmlns:ddl600=\"http://schemas.microsoft.com/analysisservices/2013/engine/600\" xmlns:ddl600_600=\"http://schemas.microsoft.com/analysisservices/2013/engine/600/600\" xmlns:ddl700=\"http://schemas.microsoft.com/analysisservices/2018/engine/700\" xmlns:ddl700_700=\"http://schemas.microsoft.com/analysisservices/2018/engine/700/700\" xmlns:ddl800=\"http://schemas.microsoft.com/analysisservices/2018/engine/800\" xmlns:ddl800_800=\"http://schemas.microsoft.com/analysisservices/2018/engine/800/800\" xmlns:ddl900=\"http://schemas.microsoft.com/analysisservices/2019/engine/900\" xmlns:ddl900_900=\"http://schemas.microsoft.com/analysisservices/2019/engine/900/900\" xmlns:ddl910=\"http://schemas.microsoft.com/analysisservices/2020/engine/910\" xmlns:ddl910_910=\"http://schemas.microsoft.com/analysisservices/2020/engine/910/910\" xmlns:ddl920=\"http://schemas.microsoft.com/analysisservices/2020/engine/920\" xmlns:ddl920_920=\"http://schemas.microsoft.com/analysisservices/2020/engine/920/920\" xmlns:ddl921=\"http://schemas.microsoft.com/analysisservices/2021/engine/921\" xmlns:ddl921_921=\"http://schemas.microsoft.com/analysisservices/2021/engine/921/921\" xmlns:ddl922=\"http://schemas.microsoft.com/analysisservices/2022/engine/922\" xmlns:ddl922_922=\"http://schemas.microsoft.com/analysisservices/2022/engine/922/922\" xmlns:ddl923=\"http://schemas.microsoft.com/analysisservices/2025/engine/923\" xmlns:ddl923_923=\"http://schemas.microsoft.com/analysisservices/2025/engine/923/923\" xmlns:ddl924=\"http://schemas.microsoft.com/analysisservices/2025/engine/924\" xmlns:ddl924_924=\"http://schemas.microsoft.com/analysisservices/2025/engine/924/924\" xmlns:ddl925=\"http://schemas.microsoft.com/analysisservices/2025/engine/925\" xmlns:ddl925_925=\"http://schemas.microsoft.com/analysisservices/2025/engine/925/925\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ObjectDefinition><Database><Name>{guid}</Name><ID>{guid}</ID><CreatedTimestamp>{ts}</CreatedTimestamp><LastSchemaUpdate>{ts}</LastSchemaUpdate><ObjectVersion>3</ObjectVersion><ObjectID>5ECFA67F-B672-40A8-9B13-90AB0422DD48</ObjectID><Ordinal>0</Ordinal><PersistLocation>2</PersistLocation><System>false</System><DataFileList>2.CryptKey.bin</DataFileList><Description/><ddl800:DbUniqueId>A104FA1F-C1D7-4D6A-8E58-4BC7CA4D5872</ddl800:DbUniqueId><AggregationPrefix/><Language>1033</Language><Collation/><ddl400:DefaultCollationVersion>100</ddl400:DefaultCollationVersion><Visible>true</Visible><MasterDataSourceID/><ProcessingPriority>0</ProcessingPriority><ddl200_200:StorageEngineUsed valuens=\"ddl500_500\">TabularMetadata</ddl200_200:StorageEngineUsed><ddl200:CompatibilityLevel>{compatibility}</ddl200:CompatibilityLevel><Translations/><DataSourceImpersonationInfo><ImpersonationMode>Default</ImpersonationMode><Account/></DataSourceImpersonationInfo><DataVersion>2</DataVersion></Database></ObjectDefinition></Load>"
    )
}

fn fill(c: &Connection, tables: &[TableData], opts: &WriteOptions, relationships: &[PreparedRelationship], now: i64, files: &mut Vec<(String, Vec<u8>)>) -> Result<i64, DmError> {
    let mut id = Ids(0);
    let culture = opts.culture.as_deref().map(str::trim).filter(|c| !c.is_empty()).unwrap_or("en-US");
    let lcid = lcid_of(culture);
    let model = id.next(); // 1
    ins(
        c,
        "Model",
        vec![
            ("ID", i(model)),
            ("Name", t("Model")),
            ("DefaultMode", i(0)),
            ("DefaultDataView", i(0)),
            ("Culture", t(culture)),
            ("ModifiedTime", i(now)),
            ("StructureModifiedTime", i(now)),
            ("FastCombine", i(0)),
            ("DataAccessOptions", t("{\n  \"legacyRedirects\": true,\n  \"returnErrorValuesAsNull\": true\n}")),
            ("DefaultMeasureID", i(0)),
            ("DefaultPowerBIDataSourceVersion", i(2)),
            ("ForceUniqueNames", i(0)),
            ("DiscourageImplicitMeasures", i(0)),
            ("DiscourageReportMeasures", i(0)),
            ("DataSourceVariablesOverrideBehavior", i(0)),
            ("DataSourceDefaultMaxConnections", i(10)),
            ("SourceQueryCulture", t(opts.source_query_culture.as_deref().unwrap_or(culture))),
            ("DiscourageCompositeModels", i(0)),
            ("DisableAutoExists", i(-1)),
            ("MaxParallelismPerRefresh", i(-1)),
            ("MaxParallelismPerQuery", i(0)),
            ("DisableSystemDefaultExpression", i(0)),
            ("DirectLakeBehavior", i(0)),
            ("ValueFilterBehavior", i(0)),
            ("SelectionExpressionBehavior", i(0)),
            ("MetadataAccessPolicy", i(0)),
            ("DefaultDirectLakeIndexingBehavior", i(0)),
        ],
    )?;
    ins(c, "Culture", vec![("ID", i(id.next())), ("ModelID", i(model)), ("Name", t(culture)), ("LinguisticMetadataID", i(0)), ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now))])?;
    let file_id = std::cell::Cell::new(1000i64);
    // version de almacenamiento de la tabla (= prefijo de los ficheros .dictionary/.idf/.idfmeta y TableStorage.Version).
    // En las muestras de Desktop sale 0 en modelos frescos y crece con cada refresco (muestra A: 2..12).
    let data_ver: i64 = if matches!(opts.storage_profile, 1 | 3) { 0 } else { 1 };
    // perfiles experimentales (1 y 3) usan la forma de nombres medida en Desktop; el resto conserva la historica
    let desktop = matches!(opts.storage_profile, 1 | 3);
    let sname_of = |s: &str| if desktop { desktop_storage_name(s) } else { storage_name(s) };
    let sf = |c: &Connection, owner: i64, otype: i64, folder: i64, name: &str| -> Result<(), DmError> {
        file_id.set(file_id.get() + 1);
        ins(c, "StorageFile", vec![("ID", i(file_id.get())), ("OwnerID", i(owner)), ("OwnerType", i(otype)), ("StorageFolderID", i(folder)), ("FileName", t(name))])
    };
    // columnas del lado uno de una relacion: Desktop las marca unicas (medido en D3d: ColumnFlags 11, Usage 0, EncodingHint 1, diccionario IsUnique)
    let mut one_side = std::collections::HashSet::new();
    for rel in relationships {
        let r = &rel.definition;
        one_side.insert((r.to_table.as_str(), r.to_column.as_str()));
        if rel.one_to_one {
            one_side.insert((r.from_table.as_str(), r.from_column.as_str()));
        }
    }
    let mut col_ids: HashMap<(String, String), (i64, i64)> = HashMap::new();
    // columnas de nivel de jerarquia: sus ids de dato alimentan el almacenamiento U$
    let level_cols: std::collections::HashSet<(String, String)> = opts.hierarchies.iter().flat_map(|h| h.levels.iter().map(move |(_, _, c)| (h.table.clone(), c.clone()))).collect();
    let mut enc_ids: HashMap<(String, String), Vec<u32>> = HashMap::new();
    let mut table_ids: HashMap<String, i64> = HashMap::new();
    let mut sort_jobs: Vec<(i64, String, String)> = Vec::new();
    // (ahsid, nombres de almacenamiento de tabla y columna, ids, va por valor) por cada columna con H$
    let mut h_jobs: Vec<(i64, String, String, Vec<u32>)> = Vec::new();
    let mut partition_fallbacks = Vec::new();
    for tb in tables {
        let rows = tb.rows() as i64;
        let tid = id.next();
        let tsid = id.next();
        let tfolder = id.next();
        let pid = id.next();
        let psid = id.next();
        let smid = id.next();
        let pfolder = id.next();
        let (map_type, nseg, per_seg) = segment_map(rows);
        let tname = format!("{} ({})", sname_of(&tb.name), tid);
        table_ids.insert(tb.name.clone(), tid);
        let calc_expr = opts.calc_tables.get(&tb.name);
        let calc_flags = calc_expr.map(|_| 2);
        let tm = opts.table_meta.get(&tb.name);
        let t_hidden = tm.is_some_and(|m| m.hidden) as i64;
        let t_sysflg = calc_flags.unwrap_or_else(|| tm.map_or(0, |m| m.system_flags));
        ins(c, "Table", vec![("ID", i(tid)), ("ModelID", i(model)), ("Name", t(&tb.name)), ("IsHidden", i(t_hidden)), ("TableStorageID", i(tsid)), ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("SystemFlags", i(t_sysflg)), ("ShowAsVariationsOnly", i(tm.is_some_and(|m| m.show_as_variations_only) as i64)), ("IsPrivate", i(tm.is_some_and(|m| m.is_private) as i64)), ("DefaultDetailRowsDefinitionID", i(0)), ("AlternateSourcePrecedence", i(0)), ("RefreshPolicyID", i(0)), ("CalculationGroupID", i(0)), ("ExcludeFromModelRefresh", i(0)), ("SystemManaged", i(tm.is_some_and(|m| m.system_managed) as i64)), ("ExcludeFromAutomaticAggregations", i(0)), ("DirectLakeIndexingBehavior", i(3)), ("DataCategory", tm.and_then(|m| m.data_category.as_deref()).map_or(Sv::Null, t)), ("Description", tm.and_then(|m| m.description.as_deref()).map_or(Sv::Null, t))])?;
        ins(c, "TableStorage", vec![("ID", i(tsid)), ("TableID", i(tid)), ("Name", t(&tname)), ("Version", i(data_ver)), ("Settings", i(4353)), ("RIViolationCount", i(0)), ("StorageFolderID", i(tfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(tfolder)), ("OwnerID", i(tsid)), ("OwnerType", i(18)), ("Path", t(&format!("{tname}.tbl")))])?;
        let mexp = calc_expr.cloned().or_else(|| opts.m_expressions.get(&tb.name).cloned()).unwrap_or_else(|| default_m(tb));
        let mode = opts.partition_modes.get(&tb.name).copied().unwrap_or(0);
        let stored_mode = if matches!(mode, 1 | 4 | 5) { 0 } else { mode };
        if stored_mode != mode {
            let synthetic = calc_expr.is_none()
                && (mexp == default_m(tb) || mexp.trim() == "let\n    Source = #table({}, {})\nin\n    Source");
            partition_fallbacks.push(serde_json::json!({
                "severity": "warning",
                "code": "OBC450",
                "table": tb.name,
                "requestedMode": mode,
                "syntheticExpression": synthetic,
                "message": "La partición se guardó como instantánea Import porque el escritor no materializa una fuente externa."
            }));
        }
        ins(c, "Partition", vec![("ID", i(pid)), ("TableID", i(tid)), ("Name", t(&tb.name)), ("DataSourceID", i(0)), ("QueryDefinition", t(&mexp)), ("State", i(1)), ("Type", i(if calc_expr.is_some() { 2 } else { 4 })), ("PartitionStorageID", i(psid)), ("Mode", i(stored_mode)), ("DataView", i(3)), ("ModifiedTime", i(now)), ("RefreshedTime", i(now)), ("SystemFlags", i(calc_flags.unwrap_or(0))), ("RetainDataTillForceCalculate", i(0)), ("RangeStart", r(0.0)), ("RangeEnd", r(0.0)), ("RangeGranularity", i(-1)), ("QueryGroupID", i(0)), ("ExpressionSourceID", i(0))])?;
        ins(c, "PartitionStorage", vec![("ID", i(psid)), ("PartitionID", i(pid)), ("Name", t(&if desktop { format!("{} ({})", desktop_storage_name(&tb.name), psid) } else { format!("{}_{:08x}", tb.name, psid) })), ("StoragePosition", i(0)), ("SegmentMapStorageID", i(smid)), ("DataObjectId", i(0)), ("StorageFolderID", i(pfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(pfolder)), ("OwnerID", i(psid)), ("OwnerType", i(20)), ("Path", t(&format!("{tname}.tbl\\{pid}.prt")))])?;
        ins(c, "SegmentMapStorage", vec![("ID", i(smid)), ("PartitionStorageID", i(psid)), ("Type", i(map_type)), ("RecordCount", i(rows)), ("SegmentCount", i(nseg)), ("RecordsPerSegment", i(per_seg))])?;

        // columna RowNumber (tipo 3) + columnas de datos
        let mut pos = 0i64;
        let rn_name = "RowNumber-2662979B-1795-4F74-8F37-6A1BA8059B61";
        let has_explicit_key = tb.columns.iter().any(|col| {
            opts.column_meta.get(&(tb.name.clone(), col.name.clone())).is_some_and(|meta| meta.is_key)
        });
        let mut cols: Vec<(String, Option<EncodedColumn>, u32)> = vec![(rn_name.to_string(), None, 6)];
        for col in &tb.columns {
            // perfil: 1 = .idf/.idfmeta + metadata Desktop; 2 = solo .idf/.idfmeta; 3 = solo metadata sqlitedb
            cols.push((col.name.clone(), Some(encode_column_with_locale(col, u8::from(matches!(opts.storage_profile, 1 | 2)), lcid as u32)?), col.data_type));
        }
        for (cname, enc, dtype) in &cols {
            let is_rn = enc.is_none();
            let cid = id.next();
            let csid = id.next();
            let dsid = id.next();
            let cpsid = id.next();
            let segid = id.next();
            let ahid = id.next();
            let ahsid = id.next();
            let sname = format!("{} ({})", sname_of(cname), cid);
            col_ids.insert((tb.name.clone(), cname.clone()), (tid, cid));
            if let Some(e) = enc.as_ref().filter(|_| level_cols.contains(&(tb.name.clone(), cname.clone()))) {
                enc_ids.insert((tb.name.clone(), cname.clone()), e.ids.clone());
            }
            let cm = opts.column_meta.get(&(tb.name.clone(), cname.clone()));
            let fmt = cm.and_then(|m| m.format.as_deref()).or_else(|| opts.column_formats.get(&(tb.name.clone(), cname.clone())).map(String::as_str));
            let is_one = one_side.contains(&(tb.name.as_str(), cname.as_str()));
            let distinct = (enc.as_ref().map_or(rows as u64, |e| e.distinct)).max(1) as i64;
            let (minid, maxid, has_nulls) = enc.as_ref().map_or((if rows == 0 { 2 } else { 3 }, rows + 2, false), |e| (e.min_id as i64, e.max_id as i64, e.has_nulls));
            // columna de datos de una tabla de 0 filas: Desktop no escribe .dictionary ni tabla H$ (medido en _Measures de muestra A)
            let empty_col = rows == 0 && !is_rn;
            // Column.Type: 1 datos, 2 calculada (DAX), 3 RowNumber, 4 columna de tabla calculada
            // (en las muestras de Desktop la tipo 4 solo lleva InferredName + SourceColumn entre corchetes).
            let ctype = if is_rn { 3 } else { match cm.map_or(1, |m| m.column_type) { 2 => 2, 4 => 4, _ => 1 } };
            let inferred_only = ctype == 4;
            let hidden = is_rn || cm.is_some_and(|m| m.hidden);
            let col_sysflg = calc_flags.or_else(|| cm.and_then(|m| m.system_flags)).unwrap_or(t_sysflg);
            let col_row = vec![
                ("ID", i(cid)),
                ("TableID", i(tid)),
                ("ExplicitName", if inferred_only { Sv::Null } else { t(cname) }),
                ("ExplicitDataType", i(*dtype as i64)),
                ("InferredName", if inferred_only { t(cname) } else { Sv::Null }),
                ("InferredDataType", i(if inferred_only || ctype == 2 { *dtype as i64 } else { 19 })),
                ("IsHidden", i(hidden as i64)),
                ("State", i(1)),
                ("IsUnique", i(is_rn as i64)),
                ("IsKey", i(((!has_explicit_key && is_rn) || cm.is_some_and(|m| m.is_key)) as i64)),
                ("IsNullable", i(!is_rn as i64)),
                ("Alignment", i(1)),
                ("TableDetailPosition", i(-1)),
                ("IsDefaultLabel", i(0)),
                ("IsDefaultImage", i(0)),
                ("SummarizeBy", i(cm.and_then(|m| m.summarize_by).unwrap_or(if is_rn { 1 } else if matches!(dtype, 6 | 8 | 10) { 1 } else { 2 }))),
                ("ColumnStorageID", i(csid)),
                ("Type", i(ctype as i64)),
                ("Expression", if ctype == 2 { cm.and_then(|m| m.expression.as_deref()).map_or(Sv::Null, t) } else { Sv::Null }),
                ("SourceColumn", if is_rn { Sv::Null } else if ctype == 2 { Sv::Null } else if inferred_only { t(&format!("[{cname}]")) } else { t(cname) }),
                ("ColumnOriginID", i(0)),
                ("FormatString", fmt.map_or(Sv::Null, t)),
                ("IsAvailableInMDX", i(1)),
                ("SortByColumnID", i(0)),
                ("AttributeHierarchyID", i(ahid)),
                ("ModifiedTime", i(now)),
                ("StructureModifiedTime", i(now)),
                ("RefreshedTime", i(31240512000000000)),
                ("SystemFlags", i(col_sysflg)),
                ("KeepUniqueRows", i(0)),
                ("DisplayOrdinal", i(cm.and_then(|m| m.display_ordinal).unwrap_or(0))),
                ("EncodingHint", i(0)),
                ("RelatedColumnDetailsID", i(0)),
                ("AlternateOfID", i(0)),
                ("EvaluationBehavior", i(1)),
                ("ExpressionContext", i(1)),
                ("StringIndexingBehavior", i(1)),
                ("FullTextIndexingBehavior", i(0)),
                ("DataCategory", cm.and_then(|m| m.data_category.as_deref()).map_or(Sv::Null, t)),
                ("Description", cm.and_then(|m| m.description.as_deref()).map_or(Sv::Null, t)),
                ("DisplayFolder", cm.and_then(|m| m.folder.as_deref()).map_or(Sv::Null, t)),
            ];
            ins(c, "Column", col_row)?;
            if let Some(target) = cm.and_then(|m| m.sort_by.as_ref()).filter(|_| !is_rn) {
                sort_jobs.push((cid, tb.name.clone(), target.clone()));
            }
            let (dbtype, xmtype) = match dtype {
                2 | 17 => (130, 2),
                8 => (5, 1),
                9 => (7, 1),
                10 => (6, 0),
                _ => (20, 0),
            };
            // Con vacios la jerarquia de atributo tiene que materializarse (tabla H$): con tipo 3 el
            // motor no puede contar el vacio (R123, medido en Desktop 2.161).
            let materialized = rows > 0 && has_nulls;
            let non_blank = enc.as_ref().map_or(0, |e| e.distinct as i64);
            ins(
                c,
                "ColumnStorage",
                vec![
                    ("ID", i(csid)),
                    ("ColumnID", i(cid)),
                    ("Name", t(&sname)),
                    ("StoragePosition", i(pos)),
                    ("DictionaryStorageID", i(dsid)),
                    ("Settings", i(if desktop || rows == 0 { if is_rn { 1 } else if cm.is_some_and(|m| m.hidden) && t_hidden != 0 { 2049 } else { 1 } } else { 1025 })),
                    ("ColumnFlags", i(if is_rn { 31 } else if is_one { 11 } else { 8 })),
                    ("Locale", i(lcid)),
                    ("BinaryCharacters", i(0)),
                    ("Statistics_DistinctStates", i(if materialized { non_blank.max(1) } else { distinct })),
                    ("Statistics_MinDataID", i(minid)),
                    ("Statistics_MaxDataID", i(maxid)),
                    ("Statistics_OriginalMinSegmentDataID", i(if empty_col { -2147483648 } else { 2 })),
                    ("Statistics_RLESortOrder", i(-1)),
                    ("Statistics_RowCount", i(rows)),
                    ("Statistics_HasNulls", i(has_nulls as i64)),
                    ("Statistics_RLERuns", i(if desktop { enc.as_ref().map_or(0, |e| e.rle_runs as i64) } else { 0 })),
                    ("Statistics_OthersRLERuns", i(if desktop { if empty_col { 1 } else { enc.as_ref().map_or(0, |e| e.packed_blocks as i64) } } else { (!is_rn) as i64 })),
                    ("Statistics_Usage", i(if is_one { 0 } else { 3 })),
                    ("Statistics_DBType", i(if is_rn { 3 } else { dbtype })),
                    ("Statistics_XMType", i(if is_rn { 0 } else { xmtype })),
                    ("Statistics_CompressionType", i(0)),
                    ("Statistics_CompressionParam", i(0)),
                    ("Statistics_EncodingHint", i((is_rn || is_one) as i64)),
                ],
            )?;
            pos += 1;
            // diccionario
            let dict_name = format!("{data_ver}.{tname}.{sname}.dictionary");
            if empty_col {
                // tabla de 0 filas: sin fichero .dictionary (StorageFileID=0), medido en _Measures de muestra A
                let is_text = matches!(dtype, 2 | 17);
                ins(c, "DictionaryStorage", vec![
                    ("ID", i(dsid)), ("ColumnStorageID", i(csid)), ("Type", i(if is_text { 1 } else { 2 })),
                    ("DataType", i(if is_text { 2 } else { *dtype as i64 })), ("DataVersion", i(data_ver)),
                    ("BaseId", i(2)), ("Magnitude", r(if is_text { 0.0 } else { 1.0 })), ("LastId", i(2)),
                    ("IsNullable", i(if is_text { 0 } else { 1 })), ("IsUnique", i(0)), ("IsOperatingOn32", i(0)),
                    ("DictionaryFlags", i(if is_text { 3 } else { 0 })), ("StorageFileID", i(0)),
                    ("Size", i(if is_text { 16896 } else { 128 })),
                ])?;
            } else if let Some((base, mag)) = enc.as_ref().and_then(|e| e.value) {
                // codificacion por valor (moneda): sin archivo de diccionario
                ins(c, "DictionaryStorage", vec![("ID", i(dsid)), ("ColumnStorageID", i(csid)), ("Type", i(2)), ("DataType", i(6)), ("DataVersion", i(0)), ("BaseId", i(base)), ("Magnitude", r(mag)), ("LastId", i(2)), ("IsNullable", i(1)), ("IsUnique", i(0)), ("IsOperatingOn32", i(0)), ("DictionaryFlags", i(0)), ("StorageFileID", i(0))])?;
            } else if let Some(e) = enc {
                ins(
                    c,
                    "DictionaryStorage",
                    vec![
                        ("ID", i(dsid)),
                        ("ColumnStorageID", i(csid)),
                        ("Type", i(1)),
                        ("DataType", i(match e.dict_type { 2 => 2, 1 => 8, _ => 6 })),
                        ("DataVersion", i(data_ver)),
                        ("BaseId", i(2)),
                        ("Magnitude", r(0.0)),
                        ("LastId", i(2 + e.distinct as i64)),
                        ("IsNullable", i(e.has_nulls as i64)),
                        ("IsUnique", i(is_one as i64)),
                        ("IsOperatingOn32", i((e.dict_type == 0 && e.dictionary.get(36..40) == Some(&[4u8, 0, 0, 0][..])) as i64)), // 1 solo si los elementos miden 4 bytes
                        ("DictionaryFlags", i(if e.dict_type == 2 { 3 } else { 0 })),
                        ("StorageFileID", i(file_id.get() + 1)),
                        ("Size", if desktop { i(e.dictionary.len() as i64) } else { Sv::Null }),
                    ],
                )?;
                sf(c, dsid, 22, tfolder, &dict_name)?;
                files.push((format!("{tname}.tbl\\{dict_name}"), e.dictionary.clone()));
            } else {
                ins(c, "DictionaryStorage", vec![("ID", i(dsid)), ("ColumnStorageID", i(csid)), ("Type", i(2)), ("DataType", i(6)), ("DataVersion", i(if desktop || rows == 0 { data_ver } else { 3 })), ("BaseId", i(-3)), ("Magnitude", r(1.0)), ("LastId", i(2)), ("IsNullable", i(1)), ("IsUnique", i(0)), ("IsOperatingOn32", i(0)), ("DictionaryFlags", i(0)), ("StorageFileID", i(0)), ("Size", if desktop || rows == 0 { i(128) } else { Sv::Null })])?;
            }
            // idf + idfmeta
            let idf_name = format!("{data_ver}.{tname}.{sname}.0.idf");
            let meta_name = format!("{idf_name}meta");
            ins(c, "ColumnPartitionStorage", vec![("ID", i(cpsid)), ("ColumnStorageID", i(csid)), ("PartitionStorageID", i(psid)), ("DataVersion", i(data_ver)), ("State", i(1)), ("SegmentStorageID", i(segid)), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, cpsid, 23, pfolder, &idf_name)?;
            ins(c, "SegmentStorage", vec![("ID", i(segid)), ("ColumnPartitionStorageID", i(cpsid)), ("SegmentCount", i(nseg)), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, segid, 24, pfolder, &meta_name)?;
            let (idf, meta) = match enc {
                Some(e) => (e.idf.clone(), e.idfmeta.clone()),
                None => row_number_files(rows as u64, super::vertipaq_write::SEGMENT_ROWS as u64),
            };
            files.push((format!("{tname}.tbl\\{pid}.prt\\{idf_name}"), idf));
            files.push((format!("{tname}.tbl\\{pid}.prt\\{meta_name}"), meta));
            ins(c, "AttributeHierarchy", vec![("ID", i(ahid)), ("ColumnID", i(cid)), ("State", i(1)), ("AttributeHierarchyStorageID", i(ahsid)), ("ModifiedTime", i(now)), ("RefreshedTime", i(31240512000000000))])?;
            let ah_stats = if desktop {
                enc.as_ref().and_then(|e| e.str_stats.as_ref()).map(|(mn, mx, ml)| (mn.clone(), mx.clone(), *ml))
            } else {
                None
            };
            ins(
                c,
                "AttributeHierarchyStorage",
                vec![
                    ("ID", i(ahsid)),
                    ("AttributeHierarchyID", i(ahid)),
                    ("SortOrder", i(0)),
                    ("OptimizationLevel", i(0)),
                    ("MaterializationType", i(if rows == 0 { 2 } else if materialized { 0 } else { 3 })),
                    ("ColumnPositionToData", i(if materialized { 0 } else { -1 })),
                    ("ColumnDataToPosition", i(if materialized { 1 } else { -1 })),
                    ("DistinctDataCount", i(if rows == 0 { 0 } else if materialized { non_blank + 1 } else { distinct })),
                    ("DataVersion", i(if desktop { 1 } else { 0 })),
                    ("StorageFileID", i(0)),
                    ("SystemTableID", i(0)),
                    ("HasStatistics", i(if desktop || rows == 0 { 1 } else { 0 })),
                    ("MinValue", ah_stats.as_ref().map_or(Sv::Null, |s| t(&s.0))),
                    ("MaxValue", ah_stats.as_ref().map_or(Sv::Null, |s| t(&s.1))),
                    ("StringValueMaxLength", if rows == 0 { i(0) } else { ah_stats.as_ref().map_or(Sv::Null, |s| i(s.2 as i64)) }),
                ],
            )?;
            if let Some(e) = enc.as_ref().filter(|_| materialized) {
                h_jobs.push((ahsid, tname.clone(), sname.clone(), e.ids.clone()));
            }
        }
    }
    // tablas de sistema H$<tabla>$<columna> (jerarquia de atributo POS_TO_ID/ID_TO_POS), solo para
    // columnas con vacios. Estructura medida en los ABF de Desktop: tabla oculta SystemFlags=1,
    // particion Type=3 Mode=2, SegmentMapStorage Type=2, columnas Type=1 sin AttributeHierarchy,
    // CPS State=3, version 0 y ficheros 0.<hname>.<col>.0.idf(meta).
    for (pahsid, pname, cname, ids) in h_jobs {
        let htid = id.next();
        let htsid = id.next();
        let htfolder = id.next();
        let hpid = id.next();
        let hpsid = id.next();
        let hsmsid = id.next();
        let hpfolder = id.next();
        let hcids: Vec<i64> = (0..2).map(|_| id.next()).collect();
        let hcsids: Vec<i64> = (0..2).map(|_| id.next()).collect();
        let hdsids: Vec<i64> = (0..2).map(|_| id.next()).collect();
        let hcpsids: Vec<i64> = (0..2).map(|_| id.next()).collect();
        let hsegids: Vec<i64> = (0..2).map(|_| id.next()).collect();
        let hname = format!("H${pname}${cname}");
        let tbl_dir = format!("{hname}$({htid}).tbl");
        let (pos, rev, seg_len) = hierarchy_values(&ids);
        let records = pos.len();
        let nseg = records.div_ceil(seg_len) as i64;
        ins(c, "Table", vec![("ID", i(htid)), ("ModelID", i(0)), ("Name", t(&hname)), ("IsHidden", i(1)), ("TableStorageID", i(htsid)), ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("SystemFlags", i(1)), ("ShowAsVariationsOnly", i(0)), ("IsPrivate", i(0)), ("DefaultDetailRowsDefinitionID", i(0)), ("AlternateSourcePrecedence", i(0)), ("RefreshPolicyID", i(0)), ("CalculationGroupID", i(0)), ("ExcludeFromModelRefresh", i(0)), ("SystemManaged", i(0)), ("ExcludeFromAutomaticAggregations", i(0)), ("DirectLakeIndexingBehavior", i(3)), ("DataCategory", Sv::Null), ("Description", Sv::Null)])?;
        ins(c, "TableStorage", vec![("ID", i(htsid)), ("TableID", i(htid)), ("Name", t(&hname)), ("Version", i(0)), ("Settings", i(4)), ("RIViolationCount", i(0)), ("StorageFolderID", i(htfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(htfolder)), ("OwnerID", i(htsid)), ("OwnerType", i(18)), ("Path", t(&tbl_dir))])?;
        ins(c, "Partition", vec![("ID", i(hpid)), ("TableID", i(htid)), ("Name", t(&hname)), ("DataSourceID", i(0)), ("QueryDefinition", Sv::Null), ("State", i(1)), ("Type", i(3)), ("PartitionStorageID", i(hpsid)), ("Mode", i(2)), ("DataView", i(3)), ("ModifiedTime", i(now)), ("RefreshedTime", i(now)), ("SystemFlags", i(1)), ("RetainDataTillForceCalculate", i(0)), ("RangeStart", r(0.0)), ("RangeEnd", r(0.0)), ("RangeGranularity", i(-1)), ("QueryGroupID", i(0)), ("ExpressionSourceID", i(0))])?;
        ins(c, "PartitionStorage", vec![("ID", i(hpsid)), ("PartitionID", i(hpid)), ("Name", t(&hname)), ("StoragePosition", i(0)), ("SegmentMapStorageID", i(hsmsid)), ("DataObjectId", i(0)), ("StorageFolderID", i(hpfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(hpfolder)), ("OwnerID", i(hpsid)), ("OwnerType", i(20)), ("Path", t(&format!("{tbl_dir}\\{hpid}.prt")))])?;
        ins(c, "SegmentMapStorage", vec![("ID", i(hsmsid)), ("PartitionStorageID", i(hpsid)), ("Type", i(2)), ("RecordCount", i(records as i64)), ("SegmentCount", i(nseg)), ("RecordsPerSegment", i(seg_len as i64))])?;
        for j in 0..2 {
            let hcol = ["POS_TO_ID", "ID_TO_POS"][j];
            ins(c, "Column", vec![
                ("ID", i(hcids[j])), ("TableID", i(htid)), ("ExplicitName", t(hcol)), ("ExplicitDataType", i(6)),
                ("InferredName", Sv::Null), ("InferredDataType", i(19)), ("IsHidden", i(0)), ("State", i(1)),
                ("IsUnique", i(0)), ("IsKey", i(0)), ("IsNullable", i(1)), ("Alignment", i(1)), ("TableDetailPosition", i(-1)),
                ("IsDefaultLabel", i(0)), ("IsDefaultImage", i(0)), ("SummarizeBy", i(1)), ("ColumnStorageID", i(hcsids[j])),
                ("Type", i(1)), ("Expression", Sv::Null), ("SourceColumn", Sv::Null), ("ColumnOriginID", i(0)),
                ("FormatString", Sv::Null), ("IsAvailableInMDX", i(1)), ("SortByColumnID", i(0)), ("AttributeHierarchyID", i(0)),
                ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("RefreshedTime", i(31240512000000000)),
                ("SystemFlags", i(1)), ("KeepUniqueRows", i(0)), ("DisplayOrdinal", i(0)), ("EncodingHint", i(0)),
                ("RelatedColumnDetailsID", i(0)), ("AlternateOfID", i(0)), ("EvaluationBehavior", i(1)), ("ExpressionContext", i(1)),
                ("StringIndexingBehavior", i(1)), ("FullTextIndexingBehavior", i(0)), ("DataCategory", Sv::Null),
                ("Description", Sv::Null), ("DisplayFolder", Sv::Null),
            ])?;
            ins(c, "ColumnStorage", vec![
                ("ID", i(hcsids[j])), ("ColumnID", i(hcids[j])), ("Name", t(hcol)), ("StoragePosition", i(j as i64)),
                ("DictionaryStorageID", i(hdsids[j])), ("Settings", i(if j == 0 { 7 } else { 5 })), ("ColumnFlags", i(0)),
                ("Locale", i(0)), ("BinaryCharacters", i(0)), ("Statistics_DistinctStates", i(1)), ("Statistics_MinDataID", i(2)),
                ("Statistics_MaxDataID", i(2)), ("Statistics_OriginalMinSegmentDataID", i(2)), ("Statistics_RLESortOrder", i(-1)),
                ("Statistics_RowCount", i(0)), ("Statistics_HasNulls", i(0)), ("Statistics_RLERuns", i(0)),
                ("Statistics_OthersRLERuns", i(0)), ("Statistics_Usage", i(3)), ("Statistics_DBType", i(0)), ("Statistics_XMType", i(0)),
                ("Statistics_CompressionType", i(0)), ("Statistics_CompressionParam", i(0)), ("Statistics_EncodingHint", i(0)),
            ])?;
            ins(c, "DictionaryStorage", vec![
                ("ID", i(hdsids[j])), ("ColumnStorageID", i(hcsids[j])), ("Type", i(0)), ("DataType", i(19)),
                ("DataVersion", i(0)), ("BaseId", i(0)), ("Magnitude", r(0.0)), ("LastId", i(0)), ("IsNullable", i(0)),
                ("IsUnique", i(0)), ("IsOperatingOn32", i(0)), ("DictionaryFlags", i(0)), ("StorageFileID", i(0)), ("Size", i(0)),
            ])?;
            let idf_name = format!("0.{hname}.{hcol}.0.idf");
            let meta_name = format!("{idf_name}meta");
            ins(c, "ColumnPartitionStorage", vec![("ID", i(hcpsids[j])), ("ColumnStorageID", i(hcsids[j])), ("PartitionStorageID", i(hpsid)), ("DataVersion", i(0)), ("State", i(3)), ("SegmentStorageID", i(hsegids[j])), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, hcpsids[j], 23, hpfolder, &idf_name)?;
            ins(c, "SegmentStorage", vec![("ID", i(hsegids[j])), ("ColumnPartitionStorageID", i(hcpsids[j])), ("SegmentCount", i(nseg)), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, hsegids[j], 24, hpfolder, &meta_name)?;
            let (idf, meta) = hierarchy_files(if j == 0 { &pos } else { &rev }, seg_len);
            let base = format!("{tbl_dir}\\{hpid}.prt");
            files.push((format!("{base}\\{idf_name}"), idf));
            files.push((format!("{base}\\{meta_name}"), meta));
        }
        c.execute("UPDATE AttributeHierarchyStorage SET SystemTableID = ? WHERE ID = ?", rusqlite::params![htid, pahsid]).map_err(sq)?;
    }
    // SortByColumnID se resuelve al final: la columna de orden puede declararse despues en otra tabla.
    for (cid, table, target) in &sort_jobs {
        if let Some(&(_, tcid)) = col_ids.get(&(table.clone(), target.clone())) {
            c.execute("UPDATE [Column] SET SortByColumnID = ? WHERE ID = ?", rusqlite::params![tcid, cid]).map_err(sq)?;
        }
    }
    for (n, v) in &opts.annotations {
        if n == PARTITION_FALLBACKS_ANNOTATION {
            continue;
        }
        ins(c, "Annotation", vec![("ID", i(id.next())), ("ObjectID", i(model)), ("ObjectType", i(1)), ("Name", t(n)), ("Value", t(v)), ("ModifiedTime", i(now))])?;
    }
    if !partition_fallbacks.is_empty() {
        let warnings = serde_json::Value::Array(partition_fallbacks).to_string();
        ins(c, "Annotation", vec![("ID", i(id.next())), ("ObjectID", i(model)), ("ObjectType", i(1)), ("Name", t(PARTITION_FALLBACKS_ANNOTATION)), ("Value", t(&warnings)), ("ModifiedTime", i(now))])?;
    }
    for function in &opts.functions {
        let (Some(name), Some(expression)) = (function["name"].as_str(), super::tmsl_enrich::str_of(&function["expression"])) else { continue };
        let property = |key: &str| function[key].as_str().map_or(Sv::Null, t);
        ins(c, "Function", vec![
            ("ID", i(id.next())), ("ModelID", i(model)), ("Name", t(name)),
            ("Expression", t(&expression)), ("Description", super::tmsl_enrich::str_of(&function["description"]).map_or(Sv::Null, |v| t(&v))),
            ("IsHidden", i(i64::from(function["isHidden"] == true))), ("State", i(1)),
            ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)),
            ("LineageTag", property("lineageTag")), ("SourceLineageTag", property("sourceLineageTag")),
        ])?;
    }
    // medidas (sin almacenamiento)
    for m in &opts.measures {
        let Some(&tid) = table_ids.get(&m.table) else { continue };
        let dt = m.data_type.filter(|t| matches!(t, 2 | 6 | 8 | 9 | 10 | 11)).unwrap_or_else(|| measure_type(&m.format));
        let measure_id = id.next();
        let mut kpi_id = 0;
        if let Some((_, k)) = opts.kpis.iter().find(|x| x.0 == m.name) {
            kpi_id = id.next();
            let mut row = vec![("ID", i(kpi_id)), ("MeasureID", i(measure_id)), ("ModifiedTime", i(now))];
            for (column, key) in ["Description", "TargetDescription", "TargetExpression", "TargetFormatString", "StatusGraphic", "StatusDescription", "StatusExpression", "TrendGraphic", "TrendDescription", "TrendExpression"].into_iter().zip(super::model_read::KPI_FIELDS) {
                row.push((column, super::tmsl_enrich::str_of(&k[key]).map_or(Sv::Null, |v| t(&v))));
            }
            ins(c, "KPI", row)?;
        }
        let mut format_id = 0;
        if let Some((_, expression)) = opts.format_strings.iter().find(|x| x.0 == m.name) {
            format_id = id.next();
            // ObjectType 8 = medida (TOM)
            ins(c, "FormatStringDefinition", vec![("ID", i(format_id)), ("ObjectID", i(measure_id)), ("ObjectType", i(8)), ("Expression", t(expression)), ("ModifiedTime", i(now)), ("State", i(1))])?;
        }
        ins(
            c,
            "Measure",
            vec![
                ("ID", i(measure_id)),
                ("TableID", i(tid)),
                ("Name", t(&m.name)),
                ("Description", m.description.as_deref().map_or(Sv::Null, t)),
                ("DataType", i(dt)),
                ("Expression", t(&m.expression)),
                ("FormatString", m.format.as_deref().map_or(Sv::Null, t)),
                ("IsHidden", i(m.hidden as i64)),
                ("State", i(1)),
                ("ModifiedTime", i(now)),
                ("StructureModifiedTime", i(now)),
                ("KPIID", i(kpi_id)),
                ("IsSimpleMeasure", i(0)),
                ("DisplayFolder", m.folder.as_deref().map_or(Sv::Null, t)),
                ("DetailRowsDefinitionID", i(0)),
                ("FormatStringDefinitionID", i(format_id)),
            ],
        )?;
    }
    // jerarquias (HierarchyStorage + Hierarchy + Level + tabla de sistema U$ con el arbol de miembros), como en las muestras de Desktop 2.160.
    // Sin el almacenamiento U$ Desktop rechaza el archivo (notes/57 §9, variantes 39-40), asi que una jerarquia sin filas o sin niveles se omite.
    let mut hier_ids: HashMap<(String, String), i64> = HashMap::new();
    for h in &opts.hierarchies {
        let Some(&tid) = table_ids.get(&h.table) else { continue };
        let Some(tb) = tables.iter().find(|x| x.name == h.table) else { continue };
        let levels: Vec<&(i64, String, String)> = h.levels.iter().filter(|(_, _, c)| col_ids.contains_key(&(h.table.clone(), c.clone())) && enc_ids.contains_key(&(h.table.clone(), c.clone()))).collect();
        if levels.is_empty() || levels.len() != h.levels.len() {
            continue;
        }
        let inputs: Vec<super::hierarchy_write::Level> = levels
            .iter()
            .map(|(_, _, c)| {
                let own = tb.columns.iter().find(|x| &x.name == c);
                let sort = opts.column_meta.get(&(h.table.clone(), c.clone())).and_then(|m| m.sort_by.as_ref()).and_then(|sb| tb.columns.iter().find(|x| &x.name == sb));
                super::hierarchy_write::Level { ids: &enc_ids[&(h.table.clone(), c.clone())], order: sort.or(own).map_or(&[][..], |x| x.values.as_slice()) }
            })
            .collect();
        let Some(tree) = super::hierarchy_write::build_tree(&inputs, tb.rows()) else { continue };
        let hid = id.next();
        let hsid = id.next();
        let mut leveldef = String::from("$");
        for (k, (_, _, cname)) in levels.iter().enumerate() {
            let (_, cid) = col_ids[&(h.table.clone(), cname.clone())];
            leveldef.push_str(&format!("{} ({cid})${}$", sname_of(cname), tree.starts[k]));
        }
        // tabla de sistema U$
        let utid = id.next();
        let utsid = id.next();
        let utfolder = id.next();
        let upid = id.next();
        let upsid = id.next();
        let usmid = id.next();
        let upfolder = id.next();
        let ucids: Vec<i64> = (0..4).map(|_| id.next()).collect();
        let ucsids: Vec<i64> = (0..4).map(|_| id.next()).collect();
        let udsids: Vec<i64> = (0..4).map(|_| id.next()).collect();
        let ucpsids: Vec<i64> = (0..4).map(|_| id.next()).collect();
        let usegids: Vec<i64> = (0..4).map(|_| id.next()).collect();
        // Desktop compone este nombre a partir de TableStorage.Name y HierarchyStorage.Name.
        let hierarchy_storage_name = format!("{} ({hid})", sname_of(&h.name));
        let uname = format!("U${} ({tid})${hierarchy_storage_name}", sname_of(&h.table));
        let utbl = format!("{uname}$({utid}).tbl");
        let nodes = tree.mid.len() as i64;
        ins(c, "Table", vec![("ID", i(utid)), ("ModelID", i(0)), ("Name", t(&uname)), ("IsHidden", i(1)), ("TableStorageID", i(utsid)), ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("SystemFlags", i(1)), ("ShowAsVariationsOnly", i(0)), ("IsPrivate", i(0)), ("DefaultDetailRowsDefinitionID", i(0)), ("AlternateSourcePrecedence", i(0)), ("RefreshPolicyID", i(0)), ("CalculationGroupID", i(0)), ("ExcludeFromModelRefresh", i(0)), ("SystemManaged", i(0)), ("ExcludeFromAutomaticAggregations", i(0)), ("DirectLakeIndexingBehavior", i(3)), ("DataCategory", Sv::Null), ("Description", Sv::Null)])?;
        ins(c, "TableStorage", vec![("ID", i(utsid)), ("TableID", i(utid)), ("Name", t(&uname)), ("Version", i(data_ver)), ("Settings", i(5)), ("RIViolationCount", i(0)), ("StorageFolderID", i(utfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(utfolder)), ("OwnerID", i(utsid)), ("OwnerType", i(18)), ("Path", t(&utbl))])?;
        ins(c, "Partition", vec![("ID", i(upid)), ("TableID", i(utid)), ("Name", t(&uname)), ("DataSourceID", i(0)), ("QueryDefinition", Sv::Null), ("State", i(1)), ("Type", i(3)), ("PartitionStorageID", i(upsid)), ("Mode", i(2)), ("DataView", i(3)), ("ModifiedTime", i(now)), ("RefreshedTime", i(31240512000000000)), ("SystemFlags", i(1)), ("RetainDataTillForceCalculate", i(0)), ("RangeStart", r(0.0)), ("RangeEnd", r(0.0)), ("RangeGranularity", i(-1)), ("QueryGroupID", i(0)), ("ExpressionSourceID", i(0))])?;
        ins(c, "PartitionStorage", vec![("ID", i(upsid)), ("PartitionID", i(upid)), ("Name", t(&uname)), ("StoragePosition", i(0)), ("SegmentMapStorageID", i(usmid)), ("DataObjectId", i(0)), ("StorageFolderID", i(upfolder))])?;
        ins(c, "StorageFolder", vec![("ID", i(upfolder)), ("OwnerID", i(upsid)), ("OwnerType", i(20)), ("Path", t(&format!("{utbl}\\{upid}.prt")))])?;
        ins(c, "SegmentMapStorage", vec![("ID", i(usmid)), ("PartitionStorageID", i(upsid)), ("Type", i(3)), ("RecordCount", i(nodes)), ("SegmentCount", i(1)), ("RecordsPerSegment", i(nodes))])?;
        let ucols: [(&str, i64, &Vec<u32>); 4] = [("MULTI_LEVEL_ID", 16, &tree.mid), ("PARENT_POS", 8, &tree.par), ("FIRST_CHILD_POS", 9, &tree.fcp), ("CHILD_COUNT", 17, &tree.cc)];
        for (j, (ucol, settings, values)) in ucols.iter().enumerate() {
            ins(c, "Column", vec![
                ("ID", i(ucids[j])), ("TableID", i(utid)), ("ExplicitName", t(ucol)), ("ExplicitDataType", i(6)),
                ("InferredName", Sv::Null), ("InferredDataType", i(19)), ("IsHidden", i(0)), ("State", i(1)),
                ("IsUnique", i(0)), ("IsKey", i(0)), ("IsNullable", i(1)), ("Alignment", i(1)), ("TableDetailPosition", i(-1)),
                ("IsDefaultLabel", i(0)), ("IsDefaultImage", i(0)), ("SummarizeBy", i(1)), ("ColumnStorageID", i(ucsids[j])),
                ("Type", i(1)), ("Expression", Sv::Null), ("SourceColumn", Sv::Null), ("ColumnOriginID", i(0)),
                ("FormatString", Sv::Null), ("IsAvailableInMDX", i(1)), ("SortByColumnID", i(0)), ("AttributeHierarchyID", i(0)),
                ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("RefreshedTime", i(31240512000000000)),
                ("SystemFlags", i(1)), ("KeepUniqueRows", i(0)), ("DisplayOrdinal", i(0)), ("EncodingHint", i(0)),
                ("RelatedColumnDetailsID", i(0)), ("AlternateOfID", i(0)), ("EvaluationBehavior", i(1)), ("ExpressionContext", i(1)),
                ("StringIndexingBehavior", i(1)), ("FullTextIndexingBehavior", i(0)), ("DataCategory", Sv::Null),
                ("Description", Sv::Null), ("DisplayFolder", Sv::Null),
            ])?;
            ins(c, "ColumnStorage", vec![
                ("ID", i(ucsids[j])), ("ColumnID", i(ucids[j])), ("Name", t(ucol)), ("StoragePosition", i(j as i64)),
                ("DictionaryStorageID", i(udsids[j])), ("Settings", i(*settings)), ("ColumnFlags", i(0)),
                ("Locale", i(0)), ("BinaryCharacters", i(10240)), ("Statistics_DistinctStates", i(1)), ("Statistics_MinDataID", i(2)),
                ("Statistics_MaxDataID", i(2)), ("Statistics_OriginalMinSegmentDataID", i(2)), ("Statistics_RLESortOrder", i(-1)),
                ("Statistics_RowCount", i(0)), ("Statistics_HasNulls", i(0)), ("Statistics_RLERuns", i(0)),
                ("Statistics_OthersRLERuns", i(0)), ("Statistics_Usage", i(3)), ("Statistics_DBType", i(0)), ("Statistics_XMType", i(0)),
                ("Statistics_CompressionType", i(0)), ("Statistics_CompressionParam", i(0)), ("Statistics_EncodingHint", i(0)),
            ])?;
            ins(c, "DictionaryStorage", vec![
                ("ID", i(udsids[j])), ("ColumnStorageID", i(ucsids[j])), ("Type", i(0)), ("DataType", i(19)),
                ("DataVersion", i(data_ver)), ("BaseId", i(0)), ("Magnitude", r(0.0)), ("LastId", i(0)), ("IsNullable", i(0)),
                ("IsUnique", i(0)), ("IsOperatingOn32", i(0)), ("DictionaryFlags", i(0)), ("StorageFileID", i(0)), ("Size", i(0)),
            ])?;
            let idf_name = format!("{data_ver}.{uname}.{ucol}.0.idf");
            let meta_name = format!("{idf_name}meta");
            ins(c, "ColumnPartitionStorage", vec![("ID", i(ucpsids[j])), ("ColumnStorageID", i(ucsids[j])), ("PartitionStorageID", i(upsid)), ("DataVersion", i(data_ver)), ("State", i(3)), ("SegmentStorageID", i(usegids[j])), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, ucpsids[j], 23, upfolder, &idf_name)?;
            ins(c, "SegmentStorage", vec![("ID", i(usegids[j])), ("ColumnPartitionStorageID", i(ucpsids[j])), ("SegmentCount", i(1)), ("StorageFileID", i(file_id.get() + 1))])?;
            sf(c, usegids[j], 24, upfolder, &meta_name)?;
            let base = format!("{utbl}\\{upid}.prt");
            files.push((format!("{base}\\{idf_name}"), super::hierarchy_write::u_idf(values)));
            files.push((format!("{base}\\{meta_name}"), super::hierarchy_write::u_idfmeta(values.len())));
        }
        hier_ids.insert((h.table.clone(), h.name.clone()), hid);
        let structure_type = if tree.natural { 1 } else { 2 };
        ins(c, "HierarchyStorage", vec![("ID", i(hsid)), ("HierarchyID", i(hid)), ("Name", t(&hierarchy_storage_name)), ("LevelDefinition", t(&leveldef)), ("MaterializationType", i(0)), ("StructureType", i(structure_type)), ("SystemTableID", i(utid))])?;
        ins(c, "Hierarchy", vec![("ID", i(hid)), ("TableID", i(tid)), ("Name", t(&h.name)), ("Description", Sv::Null), ("IsHidden", i(h.hidden as i64)), ("State", i(1)), ("HierarchyStorageID", i(hsid)), ("ModifiedTime", i(now)), ("StructureModifiedTime", i(now)), ("RefreshedTime", i(now)), ("DisplayFolder", Sv::Null), ("HideMembers", i(0))])?;
        for (ord, lname, cname) in &h.levels {
            let (_, cid) = col_ids[&(h.table.clone(), cname.clone())];
            ins(c, "Level", vec![("ID", i(id.next())), ("HierarchyID", i(hid)), ("Ordinal", i(*ord)), ("Name", t(lname)), ("Description", Sv::Null), ("ColumnID", i(cid)), ("ModifiedTime", i(now))])?;
        }
    }
    // El índice de una relación procesada normalmente reside en una tabla R$.
    let mut rel_ids: HashMap<(String, String, String), i64> = HashMap::new();
    for rel in relationships {
        let rl = &rel.definition;
        let (ft, fc) = col_ids[&(rl.from_table.clone(), rl.from_column.clone())];
        let (tt, tc) = col_ids[&(rl.to_table.clone(), rl.to_column.clone())];
        let rid = id.next();
        let rsid = id.next();
        let risid = id.next();
        let rname = format!("rel{:03}_{}_{}_{}_{}", rel.position + 1, rl.from_table, rl.from_column, rl.to_table, rl.to_column);
        // cardinalidades distintas de muchos->uno / uno->uno no tienen indice materializable: se escriben como metadatos logicos
        let storable = matches!((rel.from_card, rel.to_card), (2, 1) | (1, 1));
        let logical = matches!(opts.relationship_storage, RelationshipStorage::Logical) || !storable || rel.force_logical;
        ins(
            c,
            "Relationship",
            vec![
                ("ID", i(rid)),
                ("ModelID", i(model)),
                ("Name", t(&rname)),
                ("IsActive", i(rl.active as i64)),
                ("Type", i(1)),
                ("CrossFilteringBehavior", i(if rl.both { 2 } else { 1 })),
                ("JoinOnDateBehavior", i(if opts.rel_join_on_date.contains(&rel.position) { 2 } else { 1 })),
                ("RelyOnReferentialIntegrity", i(opts.rel_rely_on_ri.contains(&rel.position) as i64)),
                ("FromTableID", i(ft)),
                ("FromColumnID", i(fc)),
                ("FromCardinality", i(rel.from_card)),
                ("ToTableID", i(tt)),
                ("ToColumnID", i(tc)),
                ("ToCardinality", i(rel.to_card)),
                ("State", i(1)),
                ("RelationshipStorageID", i(if logical { 0 } else { rsid })),
                ("RelationshipStorage2ID", i(0)),
                ("ModifiedTime", i(now)),
                ("RefreshedTime", i(now)),
                ("SecurityFilteringBehavior", i(if opts.rel_security_both.contains(&rel.position) { 2 } else { 1 })),
            ],
        )?;
        rel_ids.insert((rl.from_table.clone(), rl.from_column.clone(), rl.to_table.clone()), rid);
        if logical {
            continue;
        }
        let name = format!("{} ({})", storage_name(&rname), rid);
        let (system_table, records) = match opts.relationship_storage {
            RelationshipStorage::Materialized | RelationshipStorage::MaterializedWithStatistics => {
                let system_name = format!("R${} ({ft})${name}", storage_name(&rl.from_table));
                relationship_index::write(
                    c,
                    &mut id,
                    &mut |owner, owner_type, folder, filename| {
                        sf(c, owner, owner_type, folder, filename)?;
                        Ok(file_id.get())
                    },
                    files,
                    &system_name,
                    now,
                    &rel.index,
                    rel.target_rows,
                    matches!(opts.relationship_storage, RelationshipStorage::MaterializedWithStatistics),
                )?
            }
            _ => (0, 0),
        };
        ins(c, "RelationshipStorage", vec![("ID", i(rsid)), ("RelationshipID", i(rid)), ("Name", t(&name)), ("DefinitionType", i(0)), ("Cardinality", i(0)), ("Flags", i(0)), ("RelationshipIndexStorageID", i(risid))])?;
        ins(c, "RelationshipIndexStorage", vec![("ID", i(risid)), ("RelationshipStorageID", i(rsid)), ("IndexType", i(1)), ("Flags", i(rel.violations as i64)), ("RecordCount", i(records)), ("SecondaryRecordCount", i(0)), ("StorageFolderID", i(0)), ("StorageFileID", i(0)), ("SystemTableID", i(system_table)), ("SecondarySystemTableID", i(0))])?;
    }
    // variaciones: la columna de fecha toma por defecto una jerarquia de su tabla relacionada
    let mut variation_targets: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for v in &opts.variations {
        let (Some(&(_, cid)), Some(&hid)) = (
            col_ids.get(&(v.table.clone(), v.column.clone())),
            hier_ids.get(&(v.hierarchy_table.clone(), v.hierarchy.clone())),
        ) else { continue };
        let source = (v.table.clone(), v.column.clone());
        let key = v.relationship.as_ref().unwrap_or(&source);
        let Some(&rid) = rel_ids.get(&(key.0.clone(), key.1.clone(), v.hierarchy_table.clone())) else {
            continue;
        };
        // Desktop 2.160 (notes/57 §9): la variacion necesita la relacion hacia la tabla destino, y la tabla destino debe llevar
        // ShowAsVariationsOnly=1 (y solo ella): se escriben juntas o ninguna.
        ins(c, "Variation", vec![("ID", i(id.next())), ("ColumnID", i(cid)), ("Name", t(&v.name)), ("Description", Sv::Null), ("RelationshipID", i(rid)), ("DefaultHierarchyID", i(hid)), ("DefaultColumnID", i(0)), ("IsDefault", i(1))])?;
        if let Some(&tt) = table_ids.get(&v.hierarchy_table) {
            variation_targets.insert(tt);
        }
    }
    c.execute("UPDATE [Table] SET ShowAsVariationsOnly = 0 WHERE ShowAsVariationsOnly <> 0", []).map_err(sq)?;
    for tt in &variation_targets {
        c.execute("UPDATE [Table] SET ShowAsVariationsOnly = 1 WHERE ID = ?", rusqlite::params![tt]).map_err(sq)?;
    }
    // parametros y consultas compartidas de M
    for e in &opts.expressions {
        if e.name.is_empty() {
            continue;
        }
        ins(c, "Expression", vec![("ID", i(id.next())), ("ModelID", i(model)), ("Name", t(&e.name)), ("Description", e.description.as_deref().map_or(Sv::Null, t)), ("Kind", i(e.kind)), ("Expression", t(&e.expression)), ("ModifiedTime", i(now)), ("MAttributes", e.m_attributes.as_deref().map_or(Sv::Null, t))])?;
    }
    // roles de seguridad de filas (RLS): Role + TablePermission por tabla
    for r in &opts.roles {
        if r.name.is_empty() {
            continue;
        }
        let rid = id.next();
        ins(c, "Role", vec![("ID", i(rid)), ("ModelID", i(model)), ("Name", t(&r.name)), ("Description", r.description.as_deref().map_or(Sv::Null, t)), ("ModelPermission", i(r.model_permission)), ("ModifiedTime", i(now))])?;
        for p in &r.permissions {
            let Some(&tid) = table_ids.get(&p.table) else {
                return Err(DmError::Format(format!("[OBC454] El rol {} filtra la tabla {}, que no existe en el modelo", r.name, p.table)));
            };
            let permission_id = id.next();
            ins(c, "TablePermission", vec![("ID", i(permission_id)), ("RoleID", i(rid)), ("TableID", i(tid)), ("FilterExpression", p.filter.as_deref().map_or(Sv::Null, t)), ("ModifiedTime", i(now)), ("State", i(p.state)), ("ErrorMessage", Sv::Null), ("MetadataPermission", i(p.metadata_permission.unwrap_or(0)))])?;
            for (column, permission) in &p.column_permissions {
                let Some(&(_, cid)) = col_ids.get(&(p.table.clone(), column.clone())) else {
                    return Err(DmError::Format(format!("[OBC454] El rol {} protege la columna {}[{column}], que no existe en el modelo", r.name, p.table)));
                };
                ins(c, "ColumnPermission", vec![("ID", i(id.next())), ("TablePermissionID", i(permission_id)), ("ColumnID", i(cid)), ("ModifiedTime", i(now)), ("MetadataPermission", i(*permission))])?;
            }
        }
        for m in &r.members {
            ins(c, "RoleMembership", vec![("ID", i(id.next())), ("RoleID", i(rid)), ("MemberName", m.name.as_deref().map_or(Sv::Null, t)), ("MemberID", m.id.as_deref().map_or(Sv::Null, t)), ("IdentityProvider", m.identity_provider.as_deref().map_or(Sv::Null, t)), ("MemberType", i(m.member_type)), ("ModifiedTime", i(now))])?;
        }
    }
    for a in &opts.object_annotations {
        let sql = format!("SELECT o.id FROM ({}) o WHERE o.type = ?1 AND o.t = ?2 AND o.n = ?3 AND NOT EXISTS (SELECT 1 FROM Annotation x WHERE x.ObjectType = ?1 AND x.ObjectID = o.id AND x.Name = ?4)", super::model_read::NAMED_OBJECTS);
        let target: Option<i64> = c.query_row(&sql, rusqlite::params![a.object_type, a.table, a.object, a.name], |r| r.get(0)).ok();
        if let Some(target) = target {
            ins(c, "Annotation", vec![("ID", i(id.next())), ("ObjectID", i(target)), ("ObjectType", i(a.object_type)), ("Name", t(&a.name)), ("Value", t(&a.value)), ("ModifiedTime", i(now))])?;
        }
    }
    let fingerprint = super::model_read::fingerprint(c)?;
    ins(c, "Annotation", vec![("ID", i(id.next())), ("ObjectID", i(model)), ("ObjectType", i(1)), ("Name", t(super::model_read::FINGERPRINT_ANNOTATION)), ("Value", t(&fingerprint)), ("ModifiedTime", i(now))])?;
    let maxid = id.0.max(file_id.get());
    for (k, v) in [
        ("MAXID", maxid),
        ("SCHEMAVERSION", 123),
        ("LASTSCHEMAVERSION", 123),
        ("LASTCUBEDATACHANGE", now),
        ("LASTCUBESCHEMACHANGE", now),
        ("DATASOURCEVERSION", 2),
        ("LASTCOMMITTED", now),
        ("LASTMETADATACHANGEFORSYNCCOMMITTED", now),
        ("LASTPBIPUBLICXMLACOMMITTEDTIME", 0),
    ] {
        c.execute("INSERT INTO DBPROPERTIES (NAME, VALUE) VALUES (?, ?)", rusqlite::params![k, v]).map_err(sq)?;
    }
    Ok(maxid)
}

/// `.idf`/`.idfmeta` de la columna RowNumber como en las muestras: ids implicitos 3.., sin palabras bit-packed (clase 703067).
/// `(Type, SegmentCount, RecordsPerSegment)` de `SegmentMapStorage`. Con varios segmentos Desktop
/// escribe `Type` 1; con 3 abre el archivo sin ninguna tabla (R152, medido en 2.161).
fn segment_map(rows: i64) -> (i64, i64, i64) {
    let per = super::vertipaq_write::SEGMENT_ROWS as i64;
    let n = (rows as u64).div_ceil(per as u64).max(1) as i64;
    (if n > 1 { 1 } else { 3 }, n, rows.min(per))
}

/// `.idf` y `.idfmeta` de RowNumber, troceados como las columnas de datos: con un solo segmento para
/// mas de `per` filas Desktop no carga el modelo (R152).
fn row_number_files(rows: u64, per: u64) -> (Vec<u8>, Vec<u8>) {
    let segs: Vec<(u64, u64)> = (0..rows.div_ceil(per).max(1)).map(|k| (k * per, (rows - k * per).min(per))).collect();
    let mut idf = Vec::new();
    let mut m = Vec::new();
    let p32 = |m: &mut Vec<u8>, v: u32| m.extend_from_slice(&v.to_le_bytes());
    let p64 = |m: &mut Vec<u8>, v: u64| m.extend_from_slice(&v.to_le_bytes());
    m.extend_from_slice(b"<1:CP\0");
    p64(&mut m, segs.len() as u64);
    for &(start, n) in &segs {
        p64(&mut idf, 16);
        p32(&mut idf, 0xFFFF_FFFF);
        p32(&mut idf, n as u32);
        idf.extend(std::iter::repeat(0u8).take(15 * 8));
        p64(&mut idf, 0);
        let first = (start + 3) as u32;
        m.extend_from_slice(b"<1:CS\0");
        p64(&mut m, n);
        p64(&mut m, 0);
        p32(&mut m, 703066);
        p32(&mut m, 703067);
        p64(&mut m, 24);
        p64(&mut m, 32);
        p64(&mut m, 2);
        m.push(0);
        p32(&mut m, first);
        m.extend_from_slice(b"<1:SS\0");
        p64(&mut m, 0);
        p32(&mut m, first);
        p32(&mut m, (start + n + 2) as u32);
        p32(&mut m, 2);
        m.extend_from_slice(&(-1i64).to_le_bytes());
        p64(&mut m, n);
        m.push(0);
        p64(&mut m, 0);
        p64(&mut m, 0);
        m.extend_from_slice(b"SS:1>\0");
        m.push(1);
        m.extend_from_slice(b"<1:CS\0");
        p64(&mut m, n);
        p64(&mut m, 0);
        m.push(0);
        m.extend_from_slice(b"CS:1>\0");
        m.extend_from_slice(b"CS:1>\0");
    }
    m.extend_from_slice(b"CP:1>\0");
    m.extend_from_slice(b"<1:SDOs\0");
    for _ in &segs {
        m.extend_from_slice(b"<1:CSDOs\0");
        m.extend_from_slice(&0i64.to_le_bytes());
        m.extend_from_slice(&16i64.to_le_bytes());
        m.extend_from_slice(b"<1:CSDOs\0");
        m.extend_from_slice(&136i64.to_le_bytes());
        m.extend_from_slice(&0i64.to_le_bytes());
        m.extend_from_slice(b"CSDOs:1>\0CSDOs:1>\0");
    }
    m.extend_from_slice(b"SDOs:1>\0");
    (idf, m)
}

/// Parte `DataModel` completa (firma XPress9 + bloques de literales) de un modelo con las tablas dadas.
pub fn write_datamodel(tables: &[TableData], opts: &WriteOptions) -> Result<Vec<u8>, DmError> {
    write_datamodel_with_report(tables, opts).map(|(data, _)| data)
}

/// Escribe el modelo y devuelve las relaciones omitidas y el motivo de cada omisión.
pub fn write_datamodel_with_report(
    tables: &[TableData],
    opts: &WriteOptions,
) -> Result<(Vec<u8>, Vec<OmittedRelationship>), DmError> {
    let (abf, omitted) = write_abf_with_report(tables, opts)?;
    Ok((super::xpress9::pack(&abf, (filetime_now() >> 4) as u32), omitted))
}

impl WriteOptions {
    /// Opciones de conservacion a partir de los metadatos leidos con `model_read::read_info`: medidas, relaciones
    /// (cardinalidad y `RelyOnReferentialIntegrity`), particiones M y calculadas, cultura, anotaciones, ordenacion por
    /// columna, ocultos, propiedades de columna/tabla, jerarquias, variaciones, parametros M y roles RLS.
    ///
    /// Lo que el volcado no lleva (p. ej. `Column.Type`/`Expression` de columnas calculadas, `SystemFlags`,
    /// `HierarchyStorage.StructureType`, `TablePermission.State`) puede completarse a mano sobre el resultado.
    ///
    /// La copia de metadatos TOM sirve para verificar fidelidad con el lector. Desktop 2.160 rechaza
    /// el modelo reescrito con todos estos metadatos, incluso con `storage_profile = 0`. La API
    /// de exportacion materializa tablas y columnas calculadas y conserva su DAX en `OpenBI.Schema`.
    pub fn from_model_info(info: &super::model_read::ModelInfo) -> WriteOptions {
        let mut o = WriteOptions::default();
        // la huella se recalcula al escribir
        o.annotations = info.annotations.iter().filter(|(n, _)| n != super::model_read::FINGERPRINT_ANNOTATION).cloned().collect();
        o.object_annotations = info.object_annotations.clone();
        o.functions = info.functions.clone();
        o.function_compatibility = info.compatibility_level;
        o.culture = info.culture.clone();
        o.source_query_culture = info.source_query_culture.clone();
        o.measures = info
            .measures
            .iter()
            .map(|m| MeasureDef {
                table: m.table.clone(),
                name: m.name.clone(),
                expression: m.expression.clone(),
                format: m.format.clone(),
                data_type: m.data_type,
                description: m.description.clone(),
                hidden: m.hidden,
                folder: m.folder.clone(),
            })
            .collect();
        for (pos, r) in info.relationships.iter().enumerate() {
            o.relationships.push(RelDef {
                from_table: r.from_table.clone(),
                from_column: r.from_column.clone(),
                to_table: r.to_table.clone(),
                to_column: r.to_column.clone(),
                active: r.active,
                both: r.both,
            });
            if let Some((f, t)) = r.cardinality.split_once(':') {
                let card = |s: &str| if s == "M" { 2 } else { 1 };
                o.rel_cardinality.insert(pos, (card(f), card(t)));
                if f == "1" && t == "1" {
                    o.one_to_one.insert(pos);
                }
            }
            if r.rely_on_ri {
                o.rel_rely_on_ri.insert(pos);
            }
            if r.join_on_date {
                o.rel_join_on_date.insert(pos);
            }
            if r.security_both {
                o.rel_security_both.insert(pos);
            }
        }
        for (t, e) in &info.m_partitions {
            o.m_expressions.insert(t.clone(), e.clone());
        }
        for (t, m) in &info.partition_modes {
            o.partition_modes.insert(t.clone(), *m);
        }
        for (t, e) in &info.calc_tables {
            o.calc_tables.insert(t.clone(), e.clone());
        }
        for (t, n, e) in &info.calc_columns {
            let cm = o.column_meta.entry((t.clone(), n.clone())).or_default();
            cm.column_type = 2;
            cm.expression = Some(e.clone());
        }
        for (t, n, s) in &info.sort_columns {
            o.column_meta.entry((t.clone(), n.clone())).or_default().sort_by = Some(s.clone());
        }
        for t in &info.hidden_tables {
            o.table_meta.entry(t.clone()).or_default().hidden = true;
        }
        for (t, cn) in &info.hidden_columns {
            o.column_meta.entry((t.clone(), cn.clone())).or_default().hidden = true;
        }
        for p in &info.column_props {
            let cm = o.column_meta.entry((p.table.clone(), p.name.clone())).or_default();
            if let Some(f) = &p.format {
                cm.format = Some(f.clone());
            }
            cm.summarize_by = p.summarize_by;
            cm.description = p.description.clone();
            cm.folder = p.folder.clone();
            cm.data_category = p.data_category.clone();
            cm.is_key = p.is_key;
            cm.display_ordinal = p.display_ordinal;
        }
        for (t, d, cat) in &info.table_props {
            let tm = o.table_meta.entry(t.clone()).or_default();
            tm.description = d.clone();
            tm.data_category = cat.clone();
        }
        for h in &info.hierarchies {
            o.hierarchies.push(HierarchyW {
                table: h.table.clone(),
                name: h.name.clone(),
                hidden: h.hidden,
                levels: h.levels.clone(),
                structure_type: 1,
            });
        }
        for v in &info.variations {
            o.variations.push(VariationW {
                table: v.table.clone(),
                column: v.column.clone(),
                name: v.name.clone(),
                hierarchy_table: v.hierarchy_table.clone(),
                hierarchy: v.hierarchy.clone(),
                relationship: None,
            });
        }
        for p in &info.parameters {
            o.expressions.push(ExpressionW {
                name: p.name.clone(),
                description: p.description.clone(),
                kind: 0,
                expression: p.expression.clone(),
                m_attributes: None,
            });
        }
        for r in &info.roles {
            let role = match o.roles.iter_mut().find(|x| x.name == r.role) {
                Some(x) => x,
                None => {
                    o.roles.push(RoleW { name: r.role.clone(), description: r.description.clone(), model_permission: r.model_permission, permissions: Vec::new(), members: info.role_members.iter().filter(|(role, _)| role == &r.role).map(|(_, m)| super::tmsl_enrich::member_of(m)).collect() });
                    o.roles.last_mut().unwrap()
                }
            };
            if r.table.is_empty() {
                continue;
            }
            role.permissions.push(RolePermW {
                table: r.table.clone(),
                filter: r.filter.clone(),
                state: 1,
                metadata_permission: r.metadata_permission,
                column_permissions: r.column_permissions.clone(),
            });
        }
        o
    }
}

/// `POS_TO_ID` e `ID_TO_POS` de una columna con vacios, y los registros por segmento (`d + 1`).
/// Las posiciones van en orden de id (diccionario ya ordenado; el vacio, id 2, primero) y el resto es 0.
fn hierarchy_values(ids: &[u32]) -> (Vec<u32>, Vec<u32>, usize) {
    let mut used: Vec<u32> = ids.iter().copied().filter(|&id| id != 2).collect();
    used.sort_unstable();
    used.dedup();
    used.insert(0, 2);
    let n = used.len();
    let total = n + 2;
    let mut pos = used.clone();
    pos.resize(total, 0);
    // los ids de diccionario son densos (2..=d+2): la inversa cabe en `total`
    let mut rev = vec![0; total];
    for (p, &id) in used.iter().enumerate() {
        rev[id as usize] = p as u32;
    }
    rev[1] = n as u32;
    (pos, rev, n)
}

/// `.idf` y `.idfmeta` de una columna H$: por segmento `u64` de palabras dobles y los valores en
/// 32 bits con al menos una palabra de relleno; el `.idfmeta` guarda el desplazamiento de cada uno.
fn hierarchy_files(values: &[u32], seg_len: usize) -> (Vec<u8>, Vec<u8>) {
    let mut idf = Vec::new();
    let mut meta = b"<1:CP\0".to_vec();
    meta.extend((values.len().div_ceil(seg_len) as u64).to_le_bytes());
    let mut offsets = Vec::new();
    for seg in values.chunks(seg_len) {
        let w = seg.len() / 2 + 1;
        offsets.push((idf.len() as u64, w as u64));
        idf.extend((w as u64).to_le_bytes());
        let end = idf.len() + 8 * w;
        for v in seg {
            idf.extend(v.to_le_bytes());
        }
        idf.resize(end, 0);

        meta.extend(b"<1:CS\0");
        meta.extend((seg.len() as u64).to_le_bytes());
        meta.extend(0u64.to_le_bytes());
        for v in [703062u32, 1, 0] {
            meta.extend(v.to_le_bytes());
        }
        meta.extend(b"<1:SS\0");
        meta.extend(0u64.to_le_bytes());
        for v in [2u32, 2, 2] {
            meta.extend(v.to_le_bytes());
        }
        meta.extend((-1i64).to_le_bytes());
        meta.extend(0u64.to_le_bytes());
        meta.push(0);
        meta.extend([0u8; 16]);
        meta.extend(b"SS:1>\0");
        meta.push(0);
        meta.extend(b"CS:1>\0");
    }
    meta.extend(b"CP:1>\0<1:SDOs\0");
    for (offset, w) in offsets {
        meta.extend(b"<1:CSDOs\0");
        meta.extend(offset.to_le_bytes());
        meta.extend(w.to_le_bytes());
        meta.extend(b"CSDOs:1>\0");
    }
    meta.extend(b"SDOs:1>\0");
    (idf, meta)
}

#[cfg(test)]
mod hierarchy_tests {
    use super::*;

    /// d = 4 con vacio: segmentos 5 y 2, como la nativa.
    #[test]
    fn h_files_have_the_native_layout() {
        let (pos, rev, seg) = hierarchy_values(&[3, 2, 4, 5, 6, 3]);
        assert_eq!((pos.as_slice(), rev.as_slice(), seg), (&[2, 3, 4, 5, 6, 0, 0][..], &[0, 5, 0, 1, 2, 3, 4][..], 5));
        let (idf, meta) = hierarchy_files(&pos, seg);
        assert_eq!((idf.len(), meta.len()), (32 + 24, 316));
        assert_eq!(&idf[..8], 3u64.to_le_bytes());
        assert_eq!(&idf[32..40], 2u64.to_le_bytes());
        // desplazamiento del segundo segmento: tras los 32 bytes del primero
        assert_eq!(&meta[meta.len() - 33..meta.len() - 25], 32u64.to_le_bytes());
    }

    #[test]
    fn row_number_is_split_like_the_data_columns() {
        const S: i64 = super::super::vertipaq_write::SEGMENT_ROWS as i64;
        assert_eq!(segment_map(0), (3, 1, 0));
        assert_eq!(segment_map(S), (3, 1, S));
        assert_eq!(segment_map(S + 1), (1, 2, S));
        use super::super::vertipaq::{parse_idf, parse_idfmeta};
        let (idf, meta) = row_number_files(10, 4);
        let metas = parse_idfmeta(&meta).unwrap();
        assert_eq!(metas.iter().map(|m| (m.records, m.min_data_id)).collect::<Vec<_>>(), [(4, 3), (4, 7), (2, 11)]);
        assert_eq!(parse_idf(&idf).unwrap().len(), 3);
        assert_eq!(parse_idfmeta(&row_number_files(0, 4).1).unwrap().len(), 1);
    }

    #[test]
    fn all_blank_column_has_one_record_segments() {
        let (pos, rev, seg) = hierarchy_values(&[2, 2]);
        assert_eq!((pos.as_slice(), rev.as_slice(), seg), (&[2, 0, 0][..], &[0, 1, 0][..], 1));
    }
}
