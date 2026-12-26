"""Genera la sección de Desktop de notes/61 a partir de informe.json."""

import argparse
from collections import Counter
import json
from pathlib import Path
import re


CAUSES = {
    "DataModelSchema": "El esquema se reconstruye desde el modelo importado y usa los valores predeterminados del exportador.",
    "DiagramLayout": "El diagrama se genera a partir del modelo en lugar de conservar el estado de Desktop.",
    "Metadata": "Metadatos de plantilla emitidos por rutas de guardado distintas.",
    "Settings": "Valores predeterminados de la sesión de exportación y ajustes de plantilla distintos.",
    "Version": "La versión declarada por el empaquetador difiere de la de Desktop.",
    "zip.parts": "El empaquetador selecciona las partes del PBIX y genera un contenedor de plantilla propio.",
    "zip.order": "La secuencia de inserción del empaquetador difiere de Desktop.",
    "zip.compression": "El empaquetador elige el método ZIP para cada parte.",
    "definition_pbir": "Se vuelve a generar el descriptor y la referencia relativa al modelo.",
    "platform": "Se regeneran u omiten los metadatos de identidad del proyecto.",
    "project": "Archivos auxiliares y parámetros de guardado del proyecto dependen del exportador.",
    "report": "La definición se reemite con esquemas, opciones o referencias a recursos diferentes.",
    "report_other": "La versión o la selección de artefactos PBIR se establece al generar el informe.",
    "pages": "La generación PBIR cambia el esquema, los estados o las propiedades de página.",
    "visuals": "La generación PBIR vuelve a emitir los contenedores, consultas y propiedades de los visuales.",
    "buttons": "La generación del visual de acción cambia su representación o la del destino.",
    "bookmarks": "La emisión PBIR cambia la representación de los estados guardados.",
    "themes": "La exportación selecciona o reescribe los recursos JSON del tema.",
    "static_resources": "La selección o la escritura de recursos estáticos difiere del guardado de Desktop.",
    "tmdl.files": "El exportador reconstruye la selección de archivos de definición.",
    "tmdl.order": "El escritor TMDL cambia el orden de las referencias comunes al guardar model.tmdl.",
    "tmdl.properties": "El escritor recompone declaraciones, expresiones y propiedades TMDL.",
    "tmdl.lineageTag": "La identidad persistente se omite o regenera al reconstruir el modelo.",
    "tmdl.quotes": "El escritor TMDL aplica su propia convención de comillas.",
}


def cause(category):
    name = category.split(".", 2)[2]
    if name.startswith("layout."):
        return "Conversión entre PBIR y Layout o regeneración de las propiedades del Layout legado."
    return CAUSES.get(name, "La selección o serialización de esta parte cambia al exportar.")


def signature(detail):
    # Conserva propiedad y sentido. Quita índices e identidades de colecciones
    # JSON y de directorios PBIR para contar la misma diferencia en varios objetos.
    path, sep, rest = detail.partition(" [")
    if sep:
        kind = rest.partition("]")[0]
        path = re.sub(r"\[[^\]]*\]", "[]", path)
        path = re.sub(r"(?<=/)\b[\da-f]{20}\b(?=[/.])", "<id>", path)
        path = re.sub(r"(?<=/)(?:LocalDateTable|DateTableTemplate)_[\da-f-]+", "<tabla-fecha>", path)
        file, _, prop = path.partition(" :: ")
        if file.endswith(".tmdl") and prop:
            file = re.sub(r"(/tables/)[^/]+\.tmdl$", r"\1<tabla>.tmdl", file)
            prop = re.sub(
                r"(^|/)(table|column|measure|partition|hierarchy|level|relationship|expression|ref table) [^/]+",
                r"\1\2 <id>",
                prop,
            )
            path = file + " :: " + prop
        return f"{path} [{kind}]"
    if " → " in detail and ":" in detail:
        return detail.split(":")[0] + " [método]"
    return detail


def code(s):
    return "`" + s.replace("`", "'").replace("|", "&#124;").replace("\n", " ") + "`"


def report(records):
    samples = [r for r in records if r.get("desktop_reference")]
    if not samples or any(not (r.get("desktop_pbit") and r.get("desktop_pbip")) for r in samples):
        raise ValueError("Faltan comparaciones de Desktop")
    samples.sort(key=lambda r: r["file"].lower())
    names = [r["file"] for r in samples]
    yield "## Comparación con guardados reales de Desktop"
    yield ""
    yield "| PBIX de entrada | PBIT Desktop | Partes D/O | PBIP Desktop | Archivos D/O | Diferencias PBIT/PBIP |"
    yield "|---|---|---:|---|---:|---:|"
    counts = Counter()
    for r in samples:
        a, b = (r[f"desktop_{kind}"] for kind in ("pbit", "pbip"))
        parts = "/".join(map(str, a["parts"]))
        files = "/".join(map(str, b["files"]))
        totals = [sum(v for k, v in r["counts"].items() if k.startswith(f"desktop.{kind}.")) for kind in ("pbit", "pbip")]
        yield f"| {code(r['file'])} | {code(a['original'])} | {parts} | {code(b['original'])} | {files} | {totals[0]}/{totals[1]} |"
        counts.update({k: v for k, v in r["counts"].items() if k.startswith("desktop.")})
    yield ""
    yield "| Presencia por plantilla (Desktop/Binam Data) | " + " | ".join(map(code, names)) + " |"
    yield "|---|" + "---:|" * len(names)
    watched = samples[0]["desktop_pbit"]["presence_desktop_binam"]
    for part in watched:
        presence = ["/".join("sí" if present else "no" for present in r["desktop_pbit"]["presence_desktop_binam"][part]) for r in samples]
        yield f"| {code(part)} | " + " | ".join(presence) + " |"
    lab = next((r["desktop_pbip"] for r in samples if r["file"] == "Laboratorio.pbix"), None)
    if lab:
        yield ""
        yield "Recuentos de Laboratorio (Desktop/Binam Data)."
        yield ""
        for label, key in (("marcadores", "bookmarks"), ("botones", "buttons"), ("archivos de tema", "themes")):
            yield f"- {label} {lab['desktop'][key]}/{lab['binam'][key]}"
    for kind in ("pbit", "pbip"):
        ordered = sorted((k for k in counts if k.startswith(f"desktop.{kind}.")), key=lambda k: (-counts[k], k))
        yield ""
        yield f"### Diferencias de {kind.upper()} frente a Desktop"
        yield ""
        yield "| Categoría | " + " | ".join(map(code, names)) + " | Total |"
        yield "|---|" + "---:|" * (len(names) + 1)
        for category in ordered:
            values = " | ".join(str(r["counts"].get(category, 0)) for r in samples)
            yield f"| {code(category)} | {values} | {counts[category]} |"
        yield ""
        yield "Hasta 20 diferencias por categoría, agrupadas por ruta y tipo y ordenadas por frecuencia. Las causas son hipótesis."
        for category in ordered:
            differences = Counter(
                signature(detail)
                for r in samples
                for detail in r["diffs"].get(category, {}).get("details", [])
            )
            assert sum(differences.values()) == counts[category], category
            lines = sorted(differences.items(), key=lambda item: (-item[1], item[0]))[:20]
            yield ""
            yield f"**{code(category)}**. {cause(category)}"
            yield ""
            yield ", ".join(f"{n}× {code(key)}" for key, n in lines) + "."


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    data = json.loads(args.report.read_text(encoding="utf-8"))
    args.output.write_text("\n".join(report(data["files"])) + "\n", encoding="utf-8")
