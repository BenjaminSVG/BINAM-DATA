#!/usr/bin/env python3
"""Aplica el cambio a Binam Data a los archivos versionados. Requiere Pillow."""

from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
REPO = "https://github.com/BenjaminSVG/BINAM-DATA"
EXCLUDED = re.compile(
    r"^(?:notes/|docs/(?:notes/|PLAN-)|(?:replica|\.claude)/)"
    r"|(?:^|/)(?:HANDOFF|CHANGELOG|AGENTS|CLAUDE)\.md$"
)
TEXT_TYPES = {
    ".css", ".html", ".js", ".json", ".lock", ".m", ".manifest", ".md",
    ".mjs", ".nsh", ".nsi", ".ps1", ".py", ".r", ".rs", ".sh", ".sql", ".svg", ".toml",
    ".txt", ".xml", ".yaml", ".yml",
}

# Las claves serializadas de proyectos y anotaciones de intercambio conservan
# su ortografía. Las rutas, ejecutables y símbolos internos sí cambian.
NAMES = re.compile(
    r'"openbi"(?=\s*:\s*1\b)|(?<=[\[,.])\s*"openbi"(?=\]\s*=\s*json!|,\s*json!\(1\))'
    r'|\bopenbi(?=:\s*1\b)'
    r'|OpenBI\.(?:Schema|ColumnTypes|Fingerprint|PartitionFallbacks|SensitiveColumns|Sql\.Native|Sql\.NavigationData)\b'
    r'|OpenBI_(?:CustomVisuals|Format|ReportState|Synonyms)\b'
    r'|crates[/\\]openbi-convert\b'
    r'|OpenBI-publico|OpenBI\.exe|OpenBI-(?:Setup|portable|Help|ReleaseNotes|setup\.log)'
    r'|OpenBI\.(?:Project|Desktop|Open|bak)\b|X-OpenBI-Token'
    r'|(?<=[A-Za-z])OpenBI|OpenBI(?=[A-Za-z0-9_])'
    r'|openbi-(?:mcp|convert)\b|OPENBI(?=\b|_)|OpenBI|openbi'
)


def rename_token(match):
    token = match[0]
    if token.startswith(("OpenBI.", "OpenBI_")) and token not in {
        "OpenBI.exe", "OpenBI.Project", "OpenBI.Desktop", "OpenBI.Open", "OpenBI.bak",
    }:
        return token
    if token not in {"openbi", "OpenBI", "OPENBI"}:
        if token.startswith("crates"):
            return token.replace("openbi", "binam")
        return {
            "OpenBI-publico": "BINAM-publico",
            "openbi-mcp": "binam-data-mcp",
            "openbi-convert": "binam-data-convert",
            "X-OpenBI-Token": "X-Binam-Token",
        }.get(token, token.replace("OpenBI", "BinamData"))
    if token == "openbi" and (match.end() < len(match.string)
                              and re.match(r":\s*1\b", match.string[match.end():])):
        return token
    if token == "OpenBI" and (
        match.start() and match.string[match.start() - 1].isascii()
        and match.string[match.start() - 1].isalpha()
        or re.match(r"[A-Za-z0-9_]", match.string[match.end():])
    ):
        return "BinamData"
    return {"openbi": "binam", "OpenBI": "Binam Data", "OPENBI": "BINAM"}[token]


def renamed_path(path):
    return re.sub(r"openbi", "binam-data" if path.startswith("skills/") else "binam",
                  path).replace("src/bin/binam-mcp.rs", "src/bin/binam-data-mcp.rs")


def project_opening(path, source):
    if path.endswith("/src/win.rs"):
        source = source.replace('x.eq_ignore_ascii_case("binam")',
                                '(x.eq_ignore_ascii_case("binam") || x.eq_ignore_ascii_case("openbi"))')
        source = source.replace('"binam" | "json"', '"binam" | "openbi" | "json"')
        source = source.replace('&["binam", "json"]', '&["binam", "openbi", "json"]')
    if path.endswith("/src/actualizar.rs"):
        source = re.sub(r'n\.ends_with\("\.binam"\) \|\| n\.ends_with\("\.binam\.json"\)(?! \|\|)',
                        '\\g<0> || n.ends_with(".openbi") || n.ends_with(".openbi.json")', source)
    if path.endswith("/mcp/paths.rs"):
        source = source.replace('"tsv", "binam", "pbix"', '"tsv", "binam", "openbi", "pbix"')
    if path.endswith("/mcp/tools.rs"):
        source = source.replace('"binam" => load_binam', '"binam" | "openbi" => load_binam')
    if path.startswith("crates/binam/web/"):
        source = re.sub(r'\\\.binam(?=\()', r'\\.(?:binam|openbi)', source)
        if path.endswith("/start.js"):
            source = source.replace(r'/\.binam$/', r'/\.(?:binam|openbi)$/')
        if path.endswith("/icons.js"):
            source = source.replace('name.toLowerCase().endsWith(".binam.json")',
                                    r'/\.(?:binam|openbi)(?:\.json)?$/i.test(name)')
        if path.endswith("/pbfile.js"):
            source = source.replace('"pbip", "bim", "binam", "json"',
                                    '"pbip", "bim", "binam", "openbi", "json"')
            source = source.replace('exts: ["binam", "json"]', 'exts: ["binam", "openbi", "json"]')
            source = source.replace('["binam", "json"].includes', '["binam", "openbi", "json"].includes')
        if path.endswith("/index.html"):
            source = source.replace('.json,.binam,.binam.json,.pbix',
                                    '.json,.binam,.binam.json,.openbi,.openbi.json,.pbix')
        if path.endswith("/trust.js"):
            source = source.replace('["json"].includes(ext[1]', '["json", "binam", "openbi"].includes(ext[1]')
            source = source.replace('["json", "binam"].includes(ext[1]', '["json", "binam", "openbi"].includes(ext[1]')
    return source


def rewrite(path, source):
    # Las correcciones de compatibilidad incorporan deliberadamente el nombre
    # antiguo. Normalizarlas antes de aplicar las reglas evita duplicados.
    source = source.replace('"binam" | "openbi"', '"binam"')
    source = source.replace('"binam", "openbi", ', '"binam", ')
    source = source.replace(', "openbi"].includes', '].includes')
    source = source.replace(' || n.ends_with(".openbi") || n.ends_with(".openbi.json")', '')
    source = source.replace('(?:binam|openbi)', 'binam')
    source = source.replace('.binam.json,.openbi,.openbi.json,', '.binam.json,')
    source = source.replace('(x.eq_ignore_ascii_case("binam") || x.eq_ignore_ascii_case("openbi"))',
                            'x.eq_ignore_ascii_case("binam")')
    source = source.replace('matches!(x.to_str().map(str::to_ascii_lowercase).as_deref(), Some("binam"))',
                            'x.eq_ignore_ascii_case("binam")')
    source = NAMES.sub(rename_token, source)
    source = project_opening(path, source)
    source = source.replace("skills/binam/", "skills/binam-data/").replace("skills\\binam\\", "skills\\binam-data\\")
    source = source.replace(" -p binam-data-convert", " -p binam-convert")
    source = source.replace('"-p", "binam-data-convert"', '"-p", "binam-convert"')
    if path in {"ext/dashcraft/Cargo.lock", "ext/dashcraft/crates/binam-convert/Cargo.toml"}:
        source = source.replace('name = "binam-data-convert"', 'name = "binam-convert"', 1) if (
            'name = "binam-convert"' not in source
        ) else source
    if path == "crates/binam-desktop/Cargo.toml":
        source = source.replace('name = "Binam Data"', 'name = "BinamData"')
    if path in {"README.md", "README.en.md"}:
        source = source.replace('>Binam Data</h1>', '>Binam Data Analysis</h1>')
        source = source.replace('**[PENDIENTE: enlace oficial a las versiones del repositorio]**',
                                f'[GitHub Releases]({REPO}/releases)')
        source = source.replace('**[PENDING: official repository releases link]**',
                                f'[GitHub Releases]({REPO}/releases)')
    if path == "SECURITY.md":
        source = re.sub(r'\*\*\[(?:PENDIENTE|PENDING):[^\n]+?\]\*\*',
                        f'[GitHub Security Advisories]({REPO}/security/advisories/new)', source)
    if path.endswith("/web/chrome.js"):
        source = source.replace('dlg("Acerca de Binam Data",', 'dlg("Acerca de Binam Data Analysis",')
        source = source.replace('currentVersion ? "Binam Data " + currentVersion : "Binam Data"',
                                'currentVersion ? "Binam Data Analysis " + currentVersion : "Binam Data Analysis"')
        source = source.replace('version.textContent = "Binam Data "', 'version.textContent = "Binam Data Analysis "')
    if path.endswith(("/web/app.js", "/web/chrome.js")):
        source = source.replace('(NAT() ? ".binam" : ".binam.json")', '".binam"')
        source = source.replace('en un archivo .binam.json (', 'en un archivo .binam (')
    if path.endswith(("/web/getdata.js", "/web/start.js")):
        source = source.replace('proyecto (.binam.json)', 'proyecto (.binam)')
    if path in {"installer/binam.nsi", "installer/portable.nsi"}:
        source = re.sub(r'^Name "Binam Data (?=Portable |\$\{VERSION\})',
                        'Name "Binam Data Analysis ', source, flags=re.M)
        source = source.replace('"ProductName" "Binam Data"', '"ProductName" "Binam Data Analysis"')
    if path == "installer/lang/setup.nsh":
        source = source.replace('Title ${LANG_SPANISH} "Instalar Binam Data ${VERSION}"',
                                'Title ${LANG_SPANISH} "Instalar Binam Data Analysis ${VERSION}"')
        source = source.replace('Title ${LANG_ENGLISH} "Install Binam Data ${VERSION}"',
                                'Title ${LANG_ENGLISH} "Install Binam Data Analysis ${VERSION}"')
    if path == "installer/generate-fileicons.py":
        source = source.replace('"binam": ("OBI",', '"binam": ("BD",')
    if path.endswith(("/mcp/mod.rs", "/mcp/protocol.rs", "/tests/mcp.rs")) or path in {"docs/GUIA-CONECTOR.md", "skills/binam-data/SKILL.md"}:
        source = re.sub(r'(?<=[«"`])binam(?=[»"`])|(?<=scope user )binam(?= --)|(?<=name: )binam(?=\r?$)',
                        'binam-data', source, flags=re.M)
        source = source.replace(r'Program Files\\Programs\\Binam Data', r'Program Files\\Binam Data')
        source = source.replace('"name: binam"', '"name: binam-data"')
        source = source.replace('scope user binam")', 'scope user binam-data")')
    if path in {"crates/binam/tests/ui_export.mjs", "crates/binam/tests/ui_chrome.mjs", "crates/binam/tests/ui_matrix.mjs"}:
        source = source.replace(".binam.json", ".binam")
    if path == "crates/binam/tests/ui_export.mjs":
        source = source.replace('openFileText("x.binam", t)', 'openFileText("x.openbi", t)')
    if path == "docs/GUIA-USUARIO.md":
        source = source.replace(" (app de escritorio) o \x60.binam.json\x60 (navegador). Se reabre.",
                                " en escritorio y navegador. Se reabre.")
    if path == "installer/test_installer.ps1":
        source = source.replace("Foreign-Binam Data", "Foreign-BinamData")
        source = source.replace(r"Binam Data\.exe", r"BinamData\.exe")
    if path == ".github/workflows/ci.yml":
        source = source.replace(
            "# with the same name (BinamData.exe from binam-desktop and binam.exe).",
            "# from separate packages (BinamData.exe from binam-desktop and binam.exe).",
        )
    return source


def generate_wordmark():
    from PIL import Image, ImageDraw, ImageFont

    desktop = ROOT / "crates/binam-desktop/assets"
    icon = Image.open(desktop / "logo256.png").convert("RGBA")
    icon.thumbnail((144, 144))
    for font_name in ("segoeuib.ttf", "DejaVuSans-Bold.ttf"):
        try:
            font = ImageFont.truetype(font_name, 60)
            break
        except OSError:
            continue
    else:
        font = ImageFont.load_default(size=60)
    name = "Binam Data"
    width = int(font.getlength(name)) + 205
    logo = Image.new("RGB", (width, 176), "white")
    logo.paste(icon, (16, 16), icon)
    ImageDraw.Draw(logo).text((178, 88), name, font=font, anchor="lm", fill="#111111")
    logo.save(ROOT / "crates/binam/web/brand/logotipo.png", optimize=True)


def main():
    from importlib.util import find_spec

    if find_spec("PIL") is None:
        raise SystemExit("Se requiere Pillow: python -m pip install Pillow")

    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode("utf-8").split("\0")
    old_directories = set()
    for name in filter(None, tracked):
        if EXCLUDED.search(name) or name in {"tools/renombrar-marca.py", "docs/RENOMBRADO.md"}:
            continue
        destination = renamed_path(name)
        old, new = ROOT / name, ROOT / destination
        if old.parent != new.parent:
            old_directories.update(ROOT / directory for directory in Path(name).parents
                                   if "openbi" in directory.as_posix())
        if old != new and old.is_file():
            if new.exists():
                raise FileExistsError(new)
            new.parent.mkdir(parents=True, exist_ok=True)
            old.rename(new)
        if not new.is_file() or (new.suffix not in TEXT_TYPES and new.name not in {
            ".dockerignore", ".gitignore", "Dockerfile", "Dockerfile.win", "LICENSE",
        }):
            continue
        original = new.read_bytes()
        try:
            source = original.decode("utf-8")
        except UnicodeDecodeError:
            continue
        updated = rewrite(destination, source).encode("utf-8")
        if original != updated:
            new.write_bytes(updated)

    # Cargo expande crates/*, inclusive si queda un directorio sin manifiesto.
    for directory in sorted(old_directories, key=lambda path: len(path.parts), reverse=True):
        if directory.is_dir() and not any(directory.iterdir()):
            directory.rmdir()

    # El generador escribe SVG con LF. Respeta el fin de línea del checkout
    # cuando Git haya materializado esos archivos con CRLF.
    icon_dirs = ("crates/binam-desktop/assets/fileicons", "crates/binam/web/brand/files")
    crlf_icons = [
        svg for folder in icon_dirs for svg in (ROOT / folder).glob("*.svg")
        if b"\r\n" in svg.read_bytes()
    ]
    for generator in ("generate-fileicons.py", "generate-installer-art.py"):
        subprocess.run([sys.executable, str(ROOT / "installer" / generator)], cwd=ROOT, check=True)
    for svg in crlf_icons:
        data = svg.read_bytes()
        svg.write_bytes(data.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
    generate_wordmark()


if __name__ == "__main__":
    main()
