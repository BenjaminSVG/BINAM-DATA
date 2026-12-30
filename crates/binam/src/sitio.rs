use crate::{fail, ok, App, Resp};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const PREFIX: &str = "/api/sitio/";
pub(crate) const MAX_BODY: usize = 34 << 20;
const MAX_BYTES: usize = 24 << 20;
const MAX_FILES: usize = 256;
const BRANCH: &str = "gh-pages";
const EXPIRY_FILE: &str = ".binam-expires-at";
const MAX_EXPIRY: u64 = 253_402_300_799;
const WORKFLOW_NAME: &str = "binam-expiry.yml";
const WORKFLOW: &str = include_str!("sitio/expiry.yml");
const INDEX: &str = include_str!("sitio/index.html");
const BAD_EXPIRY: &str = "Elige una fecha y hora de caducidad futuras.";
const WORKFLOW_SCOPE: &str =
    "Para programar la caducidad, ejecuta gh auth refresh -s workflow y vuelve a abrir esta ventana.";
const RETIRE_FAILED: &str = "El informe caducó, pero no se pudo retirar el sitio.";
const INVALID: &str = "El sitio contiene archivos inválidos o supera los límites.";
const NOT_ENCRYPTED: &str = "Solo se publican informes cifrados con contraseña.";
/// Lista cerrada de lo que puede formar un sitio: el visor y `data.json` (web/vivo/viewer.js, `FILES`).
const SITE_FILES: &[&str] = &[
    "index.html", "data.json", "style.css", "vivo/viewer.css", "vivo/viewer.js", "vivo/cifrado.js",
    "i18n.js", "lang/en-base.js", "lang/en-pq.js", "lang/en-visuals.js", "lang/en-model.js", "lang/en-server.js", "lang/en-desktop.js",
    "fmtval.js", "icons_fluent.js", "icons.js", "shell.js", "dialogos.js", "app.js", "charts.js", "viz.js", "m5.js", "interact.js",
    "model.js", "formats.js", "getdata.js", "params.js", "calcgroup.js", "vcalc.js", "elements.js", "spark.js", "ribbon3.js",
    "chrome.js", "hier.js", "meta.js", "pagefmt.js", "formats_extra.js", "datapane.js",
];
const GH_ERROR: &str =
    "GitHub no pudo completar la operación. Revisa tu sesión y los permisos del repositorio.";
use crate::github::NOT_FOUND;
const OWNERSHIP: &str = "El repositorio no pertenece a la publicación de este informe.";
const LOCAL_ERROR: &str = "No se pudo guardar el vínculo local de la publicación.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Request {
    serial: u64,
    #[serde(default)]
    repo: String,
    #[serde(default)]
    publico: bool,
    #[serde(default)]
    confidencial: bool,
    #[serde(default)]
    archivos: Vec<File>,
    caduca: Option<u64>,
}

#[derive(Deserialize)]
struct File {
    name: String,
    data: String,
}

#[derive(Deserialize, Serialize)]
struct Link {
    owner: String,
    repo: String,
    marker: String,
}

fn repo_valid(repo: &str) -> bool {
    !repo.is_empty()
        && repo.len() <= 100
        && repo.as_bytes()[0].is_ascii_alphanumeric()
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// El sobre de `web/vivo/cifrado.js`: nada más que los parámetros y el texto cifrado.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sealed {
    binam: String,
    v: u32,
    kdf: String,
    iter: u32,
    cipher: String,
    salt: String,
    iv: String,
    ct: String,
}

fn encrypted(data: &[u8]) -> bool {
    let Ok(sealed) = serde_json::from_slice::<Sealed>(data) else {
        return false;
    };
    let length = |text: &str| STANDARD.decode(text).map(|bytes| bytes.len()).ok();
    sealed.binam == "cifrado"
        && sealed.v == 1
        && sealed.kdf == "PBKDF2-SHA256"
        && sealed.cipher == "AES-256-GCM"
        && (600_000..=5_000_000).contains(&sealed.iter)
        && length(&sealed.salt) == Some(16)
        && length(&sealed.iv) == Some(12)
        && length(&sealed.ct).is_some_and(|bytes| bytes > 16)
}

fn validate(files: &[File]) -> Result<()> {
    if files.len() > MAX_FILES || !files.iter().any(|file| file.name == "index.html") {
        return Err(INVALID);
    }
    let mut files_seen = BTreeSet::new();
    let mut bytes = 0;
    let mut sealed = false;
    for file in files {
        if !SITE_FILES.contains(&file.name.as_str()) || !files_seen.insert(file.name.as_str()) {
            return Err(INVALID);
        }
        let data = STANDARD.decode(&file.data).map_err(|_| INVALID)?;
        bytes += data.len();
        if bytes > MAX_BYTES {
            return Err(INVALID);
        }
        if file.name == "data.json" {
            sealed = encrypted(&data);
        }
    }
    if sealed {
        Ok(())
    } else {
        Err(NOT_ENCRYPTED)
    }
}

fn zip(files: &[File]) -> Result<Resp> {
    validate(files)?;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in files {
        zip.start_file(&file.name, zip::write::SimpleFileOptions::default())
            .map_err(|_| INVALID)?;
        zip.write_all(&STANDARD.decode(&file.data).map_err(|_| INVALID)?)
            .map_err(|_| INVALID)?;
    }
    Ok(Resp {
        status: 200,
        ctype: "application/zip",
        body: zip.finish().map_err(|_| INVALID)?.into_inner(),
    })
}

fn locate() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exe = if cfg!(windows) { "gh.exe" } else { "gh" };
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(exe))
        .find(|file| file.is_file())
}

fn run(exe: &Path, args: &[&str], data: Option<Json>) -> Result<Json> {
    let mut command = Command::new(exe);
    command
        .arg("api")
        .arg("--include")
        .args(&args[1..])
        .current_dir(exe.parent().ok_or(GH_ERROR)?)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_ENTERPRISE_TOKEN")
        .env_remove("GITHUB_ENTERPRISE_TOKEN")
        .env_remove("BINAM_SESSION_TOKEN")
        .env_remove("GH_REPO")
        .env_remove("GH_DEBUG")
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(if data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().map_err(|_| GH_ERROR)?;
    let input = child.stdin.take().map(|mut pipe| {
        std::thread::spawn(move || pipe.write_all(data.unwrap().to_string().as_bytes()))
    });
    let pipe = child.stdout.take().unwrap();
    let output = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(4 << 20).read_to_end(&mut bytes).map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(45);
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GH_ERROR);
            }
        }
    };
    if input.is_some_and(|thread| !matches!(thread.join(), Ok(Ok(())))) {
        return Err(GH_ERROR);
    }
    let bytes = output.join().map_err(|_| GH_ERROR)?.map_err(|_| GH_ERROR)?;
    let (headers, bytes) = split_response(&bytes)?;
    if !success {
        return Err(
            if headers
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                == Some("404")
            {
                NOT_FOUND
            } else {
                GH_ERROR
            },
        );
    }
    if bytes.is_empty() {
        return Ok(Json::Null);
    }
    let mut value: Json = serde_json::from_slice(bytes).map_err(|_| GH_ERROR)?;
    if args.last() == Some(&"user") && value.is_object() {
        value["binam_workflow_scope"] = json!(workflow_scope(headers));
    }
    Ok(value)
}

fn workflow_scope(headers: &str) -> bool {
    headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .any(|(key, scopes)| {
            key.eq_ignore_ascii_case("x-oauth-scopes")
                && scopes.split(',').any(|scope| scope.trim() == "workflow")
        })
}

fn split_response(bytes: &[u8]) -> Result<(&str, &[u8])> {
    for separator in [b"\r\n\r\n".as_slice(), b"\n\n".as_slice()] {
        if let Some(at) = bytes
            .windows(separator.len())
            .position(|part| part == separator)
        {
            let headers = std::str::from_utf8(&bytes[..at]).map_err(|_| GH_ERROR)?;
            return Ok((headers, &bytes[at + separator.len()..]));
        }
    }
    Err(GH_ERROR)
}

type Gh<'a> = dyn Fn(&[&str], Option<Json>) -> Result<Json> + 'a;

enum Session {
    Cli(PathBuf),
    OAuth(crate::github::Account),
}

impl Session {
    fn load(client: Option<&str>) -> std::result::Result<Self, &'static str> {
        match client {
            Some(client) => crate::github::account(client)
                .ok()
                .flatten()
                .map(Self::OAuth)
                .ok_or("sesion"),
            None => locate().map(Self::Cli).ok_or("gh"),
        }
    }

    fn run(&self, args: &[&str], data: Option<Json>) -> Result<Json> {
        match self {
            Self::Cli(exe) => run(exe, args, data),
            Self::OAuth(account) => {
                let path = args.last().ok_or(GH_ERROR)?;
                let mut response = account.api(args[4], path, data)?;
                if *path == "user" {
                    response["binam_workflow_scope"] = json!(true);
                }
                Ok(response)
            }
        }
    }
}

fn api(gh: &Gh<'_>, method: &str, path: &str, data: Option<Json>) -> Result<Json> {
    let mut args = vec!["api", "--hostname", "github.com", "--method", method];
    if data.is_some() {
        args.extend(["--input", "-"]);
    }
    gh(&args.into_iter().chain([path]).collect::<Vec<_>>(), data)
}

fn account(gh: &Gh<'_>) -> Result<(String, bool)> {
    let user = api(gh, "GET", "user", None)?;
    let owner = user["login"]
        .as_str()
        .filter(|name| repo_valid(name))
        .ok_or(GH_ERROR)?;
    Ok((owner.to_owned(), user["binam_workflow_scope"] == true))
}

fn checked_repo(gh: &Gh<'_>, endpoint: &str, link: &Link, id: u64) -> Result<Json> {
    let repo = api(gh, "GET", endpoint, None)?;
    if repo["id"].as_u64() != Some(id)
        || repo["description"].as_str() != Some(link.marker.as_str())
        || !repo["private"].is_boolean()
        || repo["default_branch"]
            .as_str()
            .is_none_or(|branch| branch.eq_ignore_ascii_case(BRANCH))
        || repo["fork"] != false
        || repo["full_name"]
            .as_str()
            .is_none_or(|name| !name.eq_ignore_ascii_case(endpoint.trim_start_matches("repos/")))
    {
        return Err(OWNERSHIP);
    }
    Ok(repo)
}

fn replace_branch(
    gh: &Gh<'_>,
    endpoint: &str,
    link: &Link,
    id: u64,
    files: &[File],
    message: &str,
) -> Result<()> {
    checked_repo(gh, endpoint, link, id)?;
    let mut entries =
        vec![json!({"path": ".nojekyll", "mode": "100644", "type": "blob", "content": ""})];
    for file in files {
        let mut entry = json!({"path": file.name, "mode": "100644", "type": "blob"});
        let bytes = STANDARD.decode(&file.data).map_err(|_| INVALID)?;
        match std::str::from_utf8(&bytes) {
            Ok(content) if !content.contains('\0') => entry["content"] = json!(content),
            _ => {
                let blob = api(
                    gh,
                    "POST",
                    &format!("{endpoint}/git/blobs"),
                    Some(json!({"encoding": "base64", "content": file.data})),
                )?;
                entry["sha"] = json!(sha(&blob["sha"])?);
            }
        }
        entries.push(entry);
    }
    let tree = api(
        gh,
        "POST",
        &format!("{endpoint}/git/trees"),
        Some(json!({"tree": entries})),
    )?;
    let commit = api(
        gh,
        "POST",
        &format!("{endpoint}/git/commits"),
        Some(json!({"message": message, "tree": sha(&tree["sha"])?, "parents": []})),
    )?;
    let commit = sha(&commit["sha"])?;
    let branch = format!("{endpoint}/git/ref/heads/{BRANCH}");
    let existing = api(gh, "GET", &branch, None);
    checked_repo(gh, endpoint, link, id)?;
    match existing {
        Ok(_) => api(
            gh,
            "PATCH",
            &format!("{endpoint}/git/refs/heads/{BRANCH}"),
            Some(json!({"sha": commit, "force": true})),
        )?,
        Err(NOT_FOUND) => api(
            gh,
            "POST",
            &format!("{endpoint}/git/refs"),
            Some(json!({"ref": format!("refs/heads/{BRANCH}"), "sha": commit})),
        )?,
        Err(err) => return Err(err),
    };
    Ok(())
}

fn retire(gh: &Gh<'_>, endpoint: &str, link: &Link, id: u64, oauth: bool) -> Result<()> {
    let repo = checked_repo(gh, endpoint, link, id)?;
    if oauth {
        if repo["private"] != false {
            return Err(OWNERSHIP);
        }
        return match api(
            gh,
            "DELETE",
            &format!("{endpoint}/git/refs/heads/{BRANCH}"),
            None,
        ) {
            Ok(_) | Err(NOT_FOUND) => Ok(()),
            Err(err) => Err(err),
        };
    }
    let pages = format!("{endpoint}/pages");
    match api(gh, "DELETE", &pages, None) {
        Ok(_) | Err(NOT_FOUND) => {}
        Err(err) => return Err(err),
    }
    let repo = checked_repo(gh, endpoint, link, id)?;
    if repo["private"] == false {
        api(gh, "PATCH", endpoint, Some(json!({"private": true})))?;
    }
    replace_branch(
        gh,
        endpoint,
        link,
        id,
        &[],
        "Unpublish report with Binam Data",
    )
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn content_bytes(value: &Json) -> Result<Vec<u8>> {
    let content = value["content"].as_str().ok_or(GH_ERROR)?;
    STANDARD
        .decode(content.replace('\n', ""))
        .map_err(|_| GH_ERROR)
}

fn read_expiry(gh: &Gh<'_>, endpoint: &str) -> Result<Option<u64>> {
    let file = format!("{endpoint}/contents/{EXPIRY_FILE}?ref={BRANCH}");
    match api(gh, "GET", &file, None) {
        Ok(value) => {
            let bytes = content_bytes(&value)?;
            let deadline: u64 = std::str::from_utf8(&bytes)
                .map_err(|_| GH_ERROR)?
                .parse()
                .map_err(|_| GH_ERROR)?;
            if !(1..=MAX_EXPIRY).contains(&deadline) || deadline.to_string().as_bytes() != bytes {
                return Err(GH_ERROR);
            }
            Ok(Some(deadline))
        }
        Err(NOT_FOUND) => Ok(None),
        Err(err) => Err(err),
    }
}

fn install_workflow(gh: &Gh<'_>, endpoint: &str, link: &Link, id: u64, oauth: bool) -> Result<()> {
    checked_repo(gh, endpoint, link, id)?;
    let path = format!("{endpoint}/contents/.github/workflows/{WORKFLOW_NAME}");
    let template = WORKFLOW.replace("\r\n", "\n");
    let mut update = json!({
        "message": "Set up Binam Data expiration",
        "content": STANDARD.encode(&template)
    });
    match api(gh, "GET", &path, None) {
        Ok(existing) if content_bytes(&existing)? == template.as_bytes() => {
            let workflow = format!("{endpoint}/actions/workflows/{WORKFLOW_NAME}");
            if api(gh, "GET", &workflow, None)?["state"] != "active" {
                if oauth {
                    return Err("El flujo de caducidad está desactivado en GitHub.");
                }
                api(gh, "PUT", &format!("{workflow}/enable"), None)?;
            }
            return Ok(());
        }
        Ok(existing) => update["sha"] = json!(sha(&existing["sha"])?),
        Err(NOT_FOUND) => {}
        Err(err) => return Err(err),
    }
    api(gh, "PUT", &path, Some(update))?;
    Ok(())
}

fn timed_files(files: &[File], deadline: u64) -> Result<Vec<File>> {
    let mut published = Vec::with_capacity(files.len() + 1);
    let deadline = deadline.to_string();
    for file in files {
        let data = if file.name == "index.html" {
            let original = STANDARD.encode(STANDARD.decode(&file.data).map_err(|_| INVALID)?);
            STANDARD.encode(
                INDEX
                    .replace("__DEADLINE__", &deadline)
                    .replace("__REPORT__", &original),
            )
        } else {
            file.data.clone()
        };
        published.push(File {
            name: file.name.clone(),
            data,
        });
    }
    published.push(File {
        name: EXPIRY_FILE.to_owned(),
        data: STANDARD.encode(deadline),
    });
    Ok(published)
}

fn publish(
    gh: &Gh<'_>,
    owner: &str,
    link: &Link,
    path: &Path,
    files: &[File],
    expiry: Option<u64>,
    oauth: bool,
) -> Result<Json> {
    let target = format!("{owner}/{}", link.repo);
    let endpoint = format!("repos/{target}");
    let id = match read_id(path) {
        Some(id) => id,
        None => {
            let existing = if oauth {
                api(gh, "GET", &endpoint, None)
            } else {
                Err(NOT_FOUND)
            };
            let created = match existing {
                Ok(repo) if repo["description"] == link.marker => repo,
                Ok(_) => return Err(OWNERSHIP),
                Err(NOT_FOUND) => api(
                    gh,
                    "POST",
                    "user/repos",
                    Some(json!({
                        "name": link.repo, "description": link.marker, "private": !oauth, "auto_init": true
                    })),
                )?,
                Err(err) => return Err(err),
            };
            let id = created["id"].as_u64().ok_or(GH_ERROR)?;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path.with_extension("repo-id"))
                .map_err(|_| LOCAL_ERROR)?;
            write!(file, "{id}")
                .and_then(|_| file.sync_all())
                .map_err(|_| LOCAL_ERROR)?;
            id
        }
    };
    if oauth {
        let repo = checked_repo(gh, &endpoint, link, id)?;
        if repo["private"] != false {
            return Err(OWNERSHIP);
        }
        let branch = repo["default_branch"].as_str().ok_or(GH_ERROR)?;
        if branch != "main" {
            let branch: String = url::form_urlencoded::byte_serialize(branch.as_bytes()).collect();
            api(
                gh,
                "POST",
                &format!("{endpoint}/branches/{branch}/rename"),
                Some(json!({"new_name": "main"})),
            )?;
            if checked_repo(gh, &endpoint, link, id)?["default_branch"] != "main" {
                return Err("GitHub está preparando la rama main. Vuelve a intentar publicar.");
            }
        }
    }
    let timed;
    let files = if let Some(deadline) = expiry {
        install_workflow(gh, &endpoint, link, id, oauth)?;
        timed = timed_files(files, deadline)?;
        &timed
    } else {
        files
    };
    replace_branch(
        gh,
        &endpoint,
        link,
        id,
        files,
        "Publish report with Binam Data",
    )?;
    if !oauth {
        if checked_repo(gh, &endpoint, link, id)?["private"] == true {
            api(gh, "PATCH", &endpoint, Some(json!({"private": false})))?;
        }
        let pages = format!("{endpoint}/pages");
        let info = match api(gh, "GET", &pages, None) {
            Ok(info) => info,
            Err(NOT_FOUND) => api(
                gh,
                "POST",
                &pages,
                Some(json!({"source": {"branch": BRANCH, "path": "/"}, "build_type": "legacy"})),
            )?,
            Err(err) => return Err(err),
        };
        if info["source"]["branch"] != BRANCH || info["source"]["path"] != "/" {
            return Err(GH_ERROR);
        }
    }
    Ok(json!({
        "url": format!("https://{}.github.io/{}/", owner.to_ascii_lowercase(), link.repo),
        "caduca": expiry
    }))
}

fn sha(value: &Json) -> Result<&str> {
    value
        .as_str()
        .filter(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(GH_ERROR)
}

fn link_path(report: &Json) -> Option<PathBuf> {
    let id = report["githubPages"].as_str()?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME"))?)
            .join("Binam Data")
            .join("publicaciones")
            .join(id),
    )
}

fn read_id(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path.with_extension("repo-id"))
        .ok()?
        .parse()
        .ok()
}

fn read_link(path: &Path) -> Option<Link> {
    let content = std::fs::read(path).ok()?;
    let link: Link = serde_json::from_slice(&content).ok()?;
    repo_valid(&link.repo).then_some(link)
}

fn new_link(path: &Path, repo: String, owner: String) -> Result<Link> {
    let mut nonce = [0; 24];
    getrandom::getrandom(&mut nonce).map_err(|_| LOCAL_ERROR)?;
    let link = Link {
        owner,
        repo,
        marker: format!("Binam Data Pages {}", STANDARD.encode(nonce)),
    };
    std::fs::create_dir_all(path.parent().ok_or(LOCAL_ERROR)?).map_err(|_| LOCAL_ERROR)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| LOCAL_ERROR)?;
    serde_json::to_writer(&mut file, &link).map_err(|_| LOCAL_ERROR)?;
    file.sync_all().map_err(|_| LOCAL_ERROR)?;
    Ok(link)
}

fn publication_state(
    gh: &Gh<'_>,
    endpoint: &str,
    link: &Link,
    id: u64,
    oauth: bool,
) -> Result<Json> {
    let repo = checked_repo(gh, endpoint, link, id)?;
    if oauth {
        match api(
            gh,
            "GET",
            &format!("{endpoint}/git/ref/heads/{BRANCH}"),
            None,
        ) {
            Ok(_) => {}
            Err(NOT_FOUND) => return Ok(json!({"activo": false})),
            Err(err) => return Err(err),
        }
    }
    let expiry = read_expiry(gh, endpoint)?;
    if expiry.is_some_and(|deadline| deadline <= now()) {
        let withdrawn = retire(gh, endpoint, link, id, oauth).is_ok();
        return Ok(json!({
            "activo": !withdrawn, "caduca": expiry, "retirado": withdrawn,
            "error": (!withdrawn).then_some(RETIRE_FAILED),
        }));
    }
    Ok(json!({"activo": repo["private"] == false || expiry.is_some(), "caduca": expiry}))
}

fn account_link(report: &Json, gh: &Gh<'_>, owner: &str, oauth: bool) -> Option<PathBuf> {
    let legacy = link_path(report)?;
    if !oauth {
        return Some(legacy);
    }
    let current = legacy.with_file_name(format!(
        "{}-{}",
        legacy.file_name()?.to_str()?,
        owner.to_ascii_lowercase()
    ));
    if !current.exists() {
        if let (Some(link), Some(id)) = (read_link(&legacy), read_id(&legacy)) {
            if link.owner.eq_ignore_ascii_case(owner)
                && checked_repo(gh, &format!("repos/{owner}/{}", link.repo), &link, id)
                    .is_ok_and(|repo| repo["private"] == false)
            {
                return Some(legacy);
            }
        }
    }
    Some(current)
}

pub(crate) fn route(app: &App, network: bool, method: &str, path: &str, body: &[u8]) -> Resp {
    let action = path.strip_prefix(PREFIX).unwrap_or("");
    if !matches!(
        (method, action),
        ("GET", "estado") | ("POST", "zip" | "publicar" | "retirar")
    ) {
        return fail(404, "Operación desconocida.");
    }
    let client = crate::github::client_id();
    let oauth = client.is_some();
    if action == "estado" {
        let mut state = json!({"activo": false, "workflow": false});
        let mut link = if oauth {
            None
        } else {
            link_path(&app.report).as_deref().and_then(read_link)
        };
        let status = if !network {
            "red"
        } else {
            match Session::load(client.as_deref()) {
                Ok(session) => {
                    let gh = |args: &[&str], data| session.run(args, data);
                    match account(&gh) {
                        Ok((owner, workflow)) => {
                            let link_file = account_link(&app.report, &gh, &owner, oauth);
                            link = link_file.as_deref().and_then(read_link);
                            if let (Some(link), Some(id)) =
                                (link.as_ref(), link_file.as_deref().and_then(read_id))
                            {
                                let endpoint = format!("repos/{owner}/{}", link.repo);
                                let result = if owner.eq_ignore_ascii_case(&link.owner) {
                                    publication_state(&gh, &endpoint, link, id, oauth)
                                } else {
                                    Err(OWNERSHIP)
                                };
                                match result {
                                    Ok(info) => state = info,
                                    Err(error) => state["error"] = json!(error),
                                }
                            }
                            state["workflow"] = json!(workflow);
                            "ok"
                        }
                        Err(_) => "sesion",
                    }
                }
                Err(status) => status,
            }
        };
        state["estado"] = json!(status);
        state["oauth"] = json!(oauth);
        state["repo"] = json!(link.map(|link| link.repo));
        return ok(state);
    }
    let Ok(request) = serde_json::from_slice::<Request>(body) else {
        return fail(400, INVALID);
    };
    if request.serial != app.project_serial {
        return fail(409, "El informe abierto cambió.");
    }
    if action == "zip" {
        return zip(&request.archivos).unwrap_or_else(|err| fail(400, err));
    }
    if !network {
        return fail(
            403,
            "Activa las conexiones de red en Configuración > Seguridad.",
        );
    }
    if action == "publicar" {
        if request
            .caduca
            .is_some_and(|deadline| deadline <= now() || deadline > MAX_EXPIRY)
        {
            return fail(400, BAD_EXPIRY);
        }
        if !repo_valid(&request.repo) {
            return fail(400, "Usa un nombre de repositorio válido.");
        }
        let private = matches!(
            app.report["sensitivity"].as_str(),
            Some("Confidencial" | "Altamente confidencial")
        );
        if !request.publico || (private && !request.confidencial) {
            return fail(403, "Confirma que los datos serán públicos.");
        }
        if let Err(err) = validate(&request.archivos) {
            return fail(400, err);
        }
    }
    let session = match Session::load(client.as_deref()) {
        Ok(session) => session,
        Err(_) if oauth => return fail(409, crate::github::SIGN_IN),
        Err(_) => return fail(503, "Instala GitHub CLI (gh)."),
    };
    let gh = |args: &[&str], data| session.run(args, data);
    let result = (|| {
        let (owner, workflow) = account(&gh)?;
        let link_file = account_link(&app.report, &gh, &owner, oauth);
        let link = link_file.as_deref().and_then(read_link);
        if action == "retirar" {
            let link = link.ok_or(OWNERSHIP)?;
            if !link.owner.eq_ignore_ascii_case(&owner) {
                return Err(OWNERSHIP);
            }
            let endpoint = format!("repos/{owner}/{}", link.repo);
            let id = link_file.as_deref().and_then(read_id).ok_or(OWNERSHIP)?;
            retire(&gh, &endpoint, &link, id, oauth)?;
            return Ok(json!({}));
        }
        if request.caduca.is_some() && !workflow {
            return Err(WORKFLOW_SCOPE);
        }
        let path = link_file.as_deref().ok_or(LOCAL_ERROR)?;
        let link = match link {
            Some(link)
                if link.owner.eq_ignore_ascii_case(&owner)
                    && link.repo.eq_ignore_ascii_case(&request.repo) =>
            {
                link
            }
            Some(_) => return Err(OWNERSHIP),
            None => {
                match api(&gh, "GET", &format!("repos/{owner}/{}", request.repo), None) {
                    Ok(_) => return Err(OWNERSHIP),
                    Err(NOT_FOUND) => {}
                    Err(err) => return Err(err),
                }
                new_link(path, request.repo, owner.clone())?
            }
        };
        publish(
            &gh,
            &owner,
            &link,
            path,
            &request.archivos,
            request.caduca,
            oauth,
        )
    })();
    result.map(ok).unwrap_or_else(|err| fail(409, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn file(name: &str) -> File {
        File {
            name: name.into(),
            data: STANDARD.encode("content"),
        }
    }

    fn sobre() -> Json {
        json!({
            "binam": "cifrado", "v": 1, "kdf": "PBKDF2-SHA256", "iter": 600_000, "cipher": "AES-256-GCM",
            "salt": STANDARD.encode([1_u8; 16]), "iv": STANDARD.encode([2_u8; 12]), "ct": STANDARD.encode([3_u8; 40])
        })
    }

    fn datos(sealed: &Json) -> File {
        File {
            name: "data.json".into(),
            data: STANDARD.encode(sealed.to_string()),
        }
    }

    #[test]
    fn rejects_repo_injection_and_hostile_paths() {
        for repo in [
            "",
            "-x",
            "owner/repo",
            "two words",
            "a;whoami",
            "a&whoami",
            "a%2fb",
            ".git",
            "a\nb",
        ] {
            assert!(!repo_valid(repo), "{repo:?}");
            let request = json!({"serial": 0, "repo": repo, "publico": true, "archivos": [
                {"name": "index.html", "data": STANDARD.encode("content")}
            ]});
            let app = App::default();
            assert_eq!(
                route(
                    &app,
                    true,
                    "POST",
                    "/api/sitio/publicar",
                    request.to_string().as_bytes()
                )
                .status,
                400
            );
        }
        for name in [
            "../index.html",
            "a/../b",
            "/root",
            "C:/root",
            r"a\b",
            ".git/config",
            ".GIT/config",
            ".github/workflows/site.yml",
            "x/.github/workflows/site.yml",
            "a//b",
            "foo%2fbar",
            "a.",
            "NUL.txt",
            "README.md",
            "index.html/evil",
            "data/ventas-1.json",
            "data2.json",
            "Data.json",
        ] {
            assert_eq!(
                validate(&[file("index.html"), datos(&sobre()), file(name)]),
                Err(INVALID),
                "{name}"
            );
        }
        assert!(repo_valid("informe_27-v3"));
        assert_eq!(validate(&[file("index.html"), datos(&sobre())]), Ok(()));
        assert_eq!(
            validate(&[file("index.html"), file("INDEX.HTML")]),
            Err(INVALID)
        );
        let large = File {
            name: "index.html".into(),
            data: STANDARD.encode(vec![0_u8; MAX_BYTES + 1]),
        };
        assert_eq!(validate(&[large]), Err(INVALID));
        assert_eq!(
            validate(
                &(0..=MAX_FILES)
                    .map(|_| file("index.html"))
                    .collect::<Vec<_>>()
            ),
            Err(INVALID)
        );
    }

    #[test]
    fn only_the_encrypted_format_is_published_or_zipped() {
        let site = |data: File| [file("index.html"), data];
        assert_eq!(validate(&[file("index.html")]), Err(NOT_ENCRYPTED));
        assert_eq!(validate(&site(file("data.json"))), Err(NOT_ENCRYPTED));
        for (field, value) in [
            ("v", json!(2)),
            ("iter", json!(599_999)),
            ("iter", json!(5_000_001)),
            ("cipher", json!("AES-128-GCM")),
            ("kdf", json!("PBKDF2-SHA1")),
            ("salt", json!(STANDARD.encode([1_u8; 8]))),
            ("iv", json!("")),
            ("ct", json!(STANDARD.encode([3_u8; 16]))),
            ("titulo", json!("Ventas en claro")),
        ] {
            let mut sealed = sobre();
            sealed[field] = value;
            assert_eq!(validate(&site(datos(&sealed))), Err(NOT_ENCRYPTED), "{field}");
            assert!(zip(&site(datos(&sealed))).is_err());
        }
    }

    #[test]
    fn the_site_list_matches_the_viewer() {
        let viewer = include_str!("../web/vivo/viewer.js");
        let scripts = viewer.split("const SCRIPTS = [").nth(1).unwrap();
        let scripts = scripts.split(']').next().unwrap();
        for name in scripts.split(',').map(|name| name.trim().trim_matches('"')) {
            assert!(SITE_FILES.contains(&name), "{name}");
        }
        let extra = ["index.html", "data.json", "style.css", "vivo/viewer.css", "vivo/viewer.js", "vivo/cifrado.js"];
        assert_eq!(SITE_FILES.len(), scripts.split(',').count() + extra.len());
    }

    #[test]
    fn rejects_publish_when_red_or_consent_is_missing() {
        let mut app = App::default();
        let route_path = "/api/sitio/publicar";
        let mut request = json!({"serial": app.project_serial, "repo": "report"});
        assert_eq!(
            route(
                &app,
                false,
                "POST",
                route_path,
                request.to_string().as_bytes()
            )
            .status,
            403
        );
        assert_eq!(
            route(
                &app,
                true,
                "POST",
                route_path,
                request.to_string().as_bytes()
            )
            .status,
            403
        );
        request["publico"] = json!(true);
        app.report["sensitivity"] = json!("Confidencial");
        assert_eq!(
            route(
                &app,
                true,
                "POST",
                route_path,
                request.to_string().as_bytes()
            )
            .status,
            403
        );
        request["serial"] = json!(app.project_serial + 1);
        assert_eq!(
            route(
                &app,
                true,
                "POST",
                route_path,
                request.to_string().as_bytes()
            )
            .status,
            409
        );
    }

    #[test]
    fn zip_preserves_site_bytes() {
        let binary = File {
            name: "style.css".into(),
            data: STANDARD.encode([0, 128, 255]),
        };
        let response = zip(&[file("index.html"), datos(&sobre()), binary]).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(response.body)).unwrap();
        let mut bytes = Vec::new();
        archive
            .by_name("style.css")
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, [0, 128, 255]);
    }

    #[test]
    fn oauth_creates_public_repo_and_publishes_and_deletes_only_gh_pages() {
        use std::cell::Cell;
        let dir = tempfile_dir();
        let path = dir.join("site");
        let link = Link {
            owner: "ana".into(),
            repo: "report".into(),
            marker: "binam-test".into(),
        };
        let created = Cell::new(false);
        let branch = Cell::new("master");
        let active = Cell::new(false);
        let head = "0123456789012345678901234567890123456789";
        let fake = |args: &[&str], body: Option<Json>| -> Result<Json> {
            Ok(match (args[4], *args.last().unwrap()) {
                ("GET", "repos/ana/report") if created.get() => json!({
                    "full_name": "ana/report", "id": 17, "private": false, "fork": false,
                    "description": link.marker, "default_branch": branch.get()
                }),
                ("GET", "repos/ana/report") => return Err(NOT_FOUND),
                ("POST", "user/repos") => {
                    assert_eq!(
                        body.unwrap(),
                        json!({
                            "name": "report", "description": "binam-test", "private": false, "auto_init": true
                        })
                    );
                    created.set(true);
                    json!({"id": 17})
                }
                ("POST", "repos/ana/report/branches/master/rename") => {
                    assert_eq!(body.unwrap(), json!({"new_name": "main"}));
                    branch.set("main");
                    json!({})
                }
                ("POST", "repos/ana/report/git/trees") => json!({"sha": head}),
                ("POST", "repos/ana/report/git/commits") => {
                    assert_eq!(body.unwrap()["parents"], json!([]));
                    json!({"sha": head})
                }
                ("GET", "repos/ana/report/git/ref/heads/gh-pages") if active.get() => {
                    json!({"object": {"sha": head}})
                }
                ("GET", "repos/ana/report/git/ref/heads/gh-pages") => return Err(NOT_FOUND),
                ("POST", "repos/ana/report/git/refs") => {
                    assert_eq!(branch.get(), "main");
                    assert_eq!(
                        body.unwrap(),
                        json!({"ref": "refs/heads/gh-pages", "sha": head})
                    );
                    active.set(true);
                    json!({})
                }
                ("PATCH", "repos/ana/report/git/refs/heads/gh-pages") => {
                    assert_eq!(body.unwrap(), json!({"sha": head, "force": true}));
                    json!({})
                }
                ("GET", "repos/ana/report/contents/.binam-expires-at?ref=gh-pages") => {
                    return Err(NOT_FOUND)
                }
                ("DELETE", "repos/ana/report/git/refs/heads/gh-pages") if active.replace(false) => {
                    Json::Null
                }
                ("DELETE", "repos/ana/report/git/refs/heads/gh-pages") => return Err(NOT_FOUND),
                _ => panic!("Unexpected request: {args:?}"),
            })
        };
        let endpoint = "repos/ana/report";
        let files = [file("index.html")];
        assert_eq!(
            publish(&fake, "ana", &link, &path, &files, None, true).unwrap()["url"],
            "https://ana.github.io/report/"
        );
        publish(&fake, "ana", &link, &path, &files, None, true).unwrap();
        assert_eq!(
            publication_state(&fake, endpoint, &link, 17, true).unwrap()["activo"],
            true
        );
        assert_eq!(retire(&fake, endpoint, &link, 18, true), Err(OWNERSHIP));
        retire(&fake, endpoint, &link, 17, true).unwrap();
        retire(&fake, endpoint, &link, 17, true).unwrap();
        assert_eq!(
            publication_state(&fake, endpoint, &link, 17, true).unwrap()["activo"],
            false
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fake_gh_updates_only_the_owned_branch_and_rejects_a_copied_marker() {
        let checkout = tempfile_dir();
        let file_path = checkout.join("site");
        std::fs::write(file_path.with_extension("repo-id"), "17").unwrap();
        let calls = RefCell::new(Vec::new());
        let private = std::cell::Cell::new(false);
        let retired = std::cell::Cell::new(false);
        let head = "0123456789012345678901234567890123456789";
        let fake = |args: &[&str], body: Option<Json>| -> Result<Json> {
            assert_eq!(&args[..4], ["api", "--hostname", "github.com", "--method"]);
            let method = args[4];
            let path = *args.last().unwrap();
            calls
                .borrow_mut()
                .push((method.to_owned(), path.to_owned()));
            Ok(match (method, path) {
                ("GET", "repos/ana/report") => json!({
                    "full_name": "ana/report", "id": 17, "private": private.get(), "fork": false,
                    "description": "binam-test", "default_branch": "main"
                }),
                ("GET", "repos/ana/report/git/ref/heads/gh-pages") => {
                    json!({"object": {"sha": head}})
                }
                ("POST", "repos/ana/report/git/trees") => {
                    let body = body.unwrap();
                    assert!(body.get("base_tree").is_none());
                    let tree = body["tree"].as_array().unwrap();
                    if retired.get() {
                        assert!(private.get());
                        assert_eq!(tree.len(), 1);
                    } else {
                        assert_eq!(tree[1]["path"], "index.html");
                        assert_eq!(tree.len(), 2);
                    }
                    json!({"sha": head})
                }
                ("POST", "repos/ana/report/git/commits") => {
                    assert_eq!(body.unwrap()["parents"], json!([]));
                    json!({"sha": head})
                }
                ("PATCH", "repos/ana/report/git/refs/heads/gh-pages") => {
                    assert_eq!(body.unwrap(), json!({"sha": head, "force": true}));
                    json!({})
                }
                ("PATCH", "repos/ana/report") => {
                    private.set(body.unwrap()["private"].as_bool().unwrap());
                    json!({})
                }
                ("DELETE", "repos/ana/report/pages") => {
                    retired.set(true);
                    Json::Null
                }
                ("GET", "repos/ana/report/pages") => return Err(NOT_FOUND),
                ("POST", "repos/ana/report/pages") => {
                    let body = body.unwrap();
                    assert_eq!(body["source"]["branch"], BRANCH);
                    body
                }
                _ => panic!("Unexpected fake gh request: {args:?}"),
            })
        };
        let link = Link {
            owner: "ana".into(),
            repo: "report".into(),
            marker: "binam-test".into(),
        };
        let files = [file("index.html")];
        assert_eq!(
            publish(&fake, "ana", &link, &file_path, &files, None, false).unwrap()["url"],
            "https://ana.github.io/report/"
        );
        retire(&fake, "repos/ana/report", &link, 17, false).unwrap();
        assert!(private.get());
        retired.set(false);
        publish(&fake, "ana", &link, &file_path, &files, None, false).unwrap();
        assert!(!private.get());

        calls.borrow_mut().clear();
        std::fs::write(file_path.with_extension("repo-id"), "18").unwrap();
        assert_eq!(
            publish(&fake, "ana", &link, &file_path, &files, None, false),
            Err(OWNERSHIP)
        );
        assert_eq!(
            *calls.borrow(),
            [("GET".to_owned(), "repos/ana/report".to_owned())]
        );
        std::fs::remove_dir_all(checkout).unwrap();
    }

    #[test]
    fn fake_gh_installs_the_fixed_workflow_and_retires_an_expired_site() {
        let dir = tempfile_dir();
        let path = dir.join("site");
        std::fs::write(path.with_extension("repo-id"), "17").unwrap();
        let link = Link {
            owner: "ana".into(),
            repo: "report".into(),
            marker: "binam-test".into(),
        };
        let endpoint = "repos/ana/report";
        let head = "0123456789012345678901234567890123456789";
        let deadline = now() + 3600;
        let private = std::cell::Cell::new(false);
        let expires = std::cell::Cell::new(None);
        let installed = std::cell::Cell::new(false);
        let fake = |args: &[&str], body: Option<Json>| -> Result<Json> {
            Ok(match (args[4], *args.last().unwrap()) {
                ("GET", "repos/ana/report") => json!({
                    "full_name": "ana/report", "id": 17, "private": private.get(), "fork": false,
                    "description": "binam-test", "default_branch": "main"
                }),
                ("GET", "repos/ana/report/contents/.github/workflows/binam-expiry.yml") => {
                    return Err(NOT_FOUND)
                }
                ("PUT", "repos/ana/report/contents/.github/workflows/binam-expiry.yml") => {
                    let body = body.unwrap();
                    assert!(body.get("branch").is_none());
                    assert_eq!(
                        content_bytes(&body).unwrap(),
                        WORKFLOW.replace("\r\n", "\n").as_bytes()
                    );
                    installed.set(true);
                    Json::Null
                }
                ("GET", "repos/ana/report/contents/.binam-expires-at?ref=gh-pages") => {
                    let Some(date): Option<u64> = expires.get() else {
                        return Err(NOT_FOUND);
                    };
                    json!({"content": STANDARD.encode(date.to_string())})
                }
                ("GET", "repos/ana/report/git/ref/heads/gh-pages") => {
                    json!({"object": {"sha": head}})
                }
                ("POST", "repos/ana/report/git/trees") => {
                    let body = body.unwrap();
                    let tree = body["tree"].as_array().unwrap();
                    if private.get() {
                        assert_eq!(tree.len(), 1);
                        expires.set(None);
                    } else {
                        assert!(installed.get());
                        assert_eq!(tree[1]["path"], "index.html");
                        let index = tree[1]["content"].as_str().unwrap();
                        assert!(index.contains(&format!("const deadline = {deadline} * 1000;")));
                        assert!(index.contains("Este informe caducó"));
                        assert_eq!(tree[2]["path"], EXPIRY_FILE);
                        assert_eq!(tree[2]["content"], deadline.to_string());
                        expires.set(Some(deadline));
                    }
                    json!({"sha": head})
                }
                ("POST", "repos/ana/report/git/commits") => {
                    assert_eq!(body.unwrap()["parents"], json!([]));
                    json!({"sha": head})
                }
                ("PATCH", "repos/ana/report/git/refs/heads/gh-pages") => json!({}),
                ("GET", "repos/ana/report/pages") => {
                    json!({"source": {"branch": BRANCH, "path": "/"}})
                }
                ("DELETE", "repos/ana/report/pages") => Json::Null,
                ("PATCH", "repos/ana/report") => {
                    assert_eq!(body.unwrap(), json!({"private": true}));
                    private.set(true);
                    Json::Null
                }
                _ => panic!("Unexpected fake gh request: {args:?}"),
            })
        };
        let files = [file("index.html")];
        assert_eq!(
            publish(&fake, "ana", &link, &path, &files, Some(deadline), false).unwrap()["caduca"],
            deadline
        );
        assert_eq!(
            publication_state(&fake, endpoint, &link, 17, false).unwrap()["caduca"],
            deadline
        );
        assert!(!private.get());
        expires.set(Some(now() - 1));
        assert_eq!(
            publication_state(&fake, endpoint, &link, 17, false).unwrap()["retirado"],
            true
        );
        assert!(private.get());
        assert_eq!(
            publication_state(&fake, endpoint, &link, 17, false).unwrap()["activo"],
            false
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn workflow_scope_uses_the_oauth_header_and_exact_scope() {
        assert!(workflow_scope(
            "HTTP/2.0 200 OK\r\nX-Oauth-Scopes: repo, workflow, read:org"
        ));
        assert!(!workflow_scope(
            "HTTP/2.0 200 OK\r\nX-Oauth-Scopes: repo, no-workflow"
        ));
        assert!(!workflow_scope("X-Accepted-Oauth-Scopes: workflow"));
    }

    fn tempfile_dir() -> PathBuf {
        let mut random = [0_u8; 8];
        getrandom::getrandom(&mut random).unwrap();
        let dir = std::env::temp_dir().join(format!("binam-sitio-{}", u64::from_ne_bytes(random)));
        std::fs::create_dir(&dir).unwrap();
        dir
    }
}
