use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    // icon, manifest (Common Controls v6 is required by the native dialogs) and version info only for Windows targets
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<&str> = v.split(|c: char| !c.is_ascii_digit()).collect();
    let num = format!("{},{},{},0", n[0], n[1], n[2]);
    let a = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let p = |f: &str| a.join(f).to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
    let rc = format!(
        r#"1 ICON "{}"
1 24 "{}"
1 VERSIONINFO
FILEVERSION {num}
PRODUCTVERSION {num}
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "Binam Data contributors"
   VALUE "FileDescription", "Binam Data - open-source DAX BI tool"
   VALUE "FileVersion", "{v}"
   VALUE "InternalName", "Binam Data"
   VALUE "LegalCopyright", "Copyright (c) 2026 Binam Data contributors. MIT License."
   VALUE "OriginalFilename", "BinamData.exe"
   VALUE "ProductName", "Binam Data"
   VALUE "ProductVersion", "{v}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#,
        p("icon.ico"),
        p("app.manifest")
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.rc");
    fs::write(&out, rc).unwrap();
    embed_resource::compile(out, embed_resource::NONE).manifest_required().unwrap();
}
