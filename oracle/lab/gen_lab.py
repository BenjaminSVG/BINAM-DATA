"""Genera el laboratorio PBIR a partir de muestras locales guardadas en Desktop."""

import argparse
from collections import defaultdict
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import re
import shutil


ROOT = Path("D:/obi-build")
TITLE = "Laboratorio_visuales"

# La numeración coincide con paneles.md. Un asterisco señala un visualType provisional.
# Los roles de las muestras tienen prioridad sobre los mapeos de notes/64 y SPECS.
CASES = [
    ("barChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("columnChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("clusteredBarChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("clusteredColumnChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("hundredPercentStackedBarChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("hundredPercentStackedColumnChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("lineChart", "Category=date Y=visits Series=visit_type Tooltips=patients"),
    ("areaChart", "Category=date Y=visits Series=visit_type Tooltips=patients"),
    ("stackedAreaChart", "Category=date Y=visits Series=visit_type Tooltips=patients"),
    ("hundredPercentStackedAreaChart", "Category=date Y=visits Series=visit_type Tooltips=patients"),
    ("lineStackedColumnComboChart", "Category=day Y=visits Y2=patients Series=visit_type Tooltips=outpatient"),
    ("lineClusteredColumnComboChart", "Category=day Y=visits Y2=patients Series=visit_type Tooltips=outpatient"),
    ("ribbonChart", "Category=day Y=visits Series=visit_type Tooltips=patients"),
    ("waterfallChart", "Category=day Y=visits Breakdown=visit_type Tooltips=patients"),
    ("funnel", "Category=status Y=visits Tooltips=patients"),
    ("scatterChart", "Category=doctor Series=specialty X=patients Y=visits Size=outpatient Play=month Tooltips=new_patients"),
    ("pieChart", "Category=status Y=visits Tooltips=patients"),
    ("donutChart", "Category=status Y=visits Tooltips=patients"),
    ("treemap", "Group=status Details=visit_type Values=visits Tooltips=patients"),
    ("map", "Size=visits Series=visit_type Tooltips=patients"),
    ("filledMap", "Series=visit_type Tooltips=visits"),
    ("shapeMap", "Color=visits Tooltips=patients"),
    ("azureMap*", ""),
    ("gauge", "Y=visits TargetValue=patients MinValue=minimum MaxValue=maximum Tooltips=outpatient"),
    ("cardVisual", "Data=visits,patients Rows=status"),
    ("kpi", "Indicator=visits TrendLine=date Goal=patients"),
    ("slicer", "Values=status"),
    ("tableEx", "Values=status,visit_type,visits,patients"),
    ("pivotTable", "Rows=status Columns=visit_type Values=visits,patients"),
    ("scriptVisual", "Values=age,patient_id"),
    ("pythonVisual", "Values=age,patient_id"),
    ("keyDriversVisual", "Target=visits Explain=visit_type,status"),
    ("decompositionTreeVisual", "Analyze=visits Explain=status,visit_type"),
    ("aiNarratives", ""),
    ("goalVisual*", ""),
    ("ganttChart*", ""),
    ("paginatedReportVisual*", ""),
    ("advancedSlicerVisual", "Values=status"),
    ("listSlicerVisual*", "Values=status"),
    ("textSlicer*", "Values=status"),
    ("image", ""),
    ("esriVisual*", ""),
    ("powerAppsVisual*", ""),
    ("powerAutomateVisual*", ""),
]

# Variantes que no ocupan una entrada propia del panel se dejan en blanco en notes/64.
NOTE_VISUALS = """Barras apiladas|Columnas apiladas|Barras agrupadas|Columnas agrupadas|Barras 100 % apiladas|Columnas 100 % apiladas|Líneas|Áreas|Áreas apiladas|Áreas 100 % apiladas|Líneas y columnas apiladas|Líneas y columnas agrupadas|Cintas|Cascada|Embudo|Dispersión|Circular|Anillos|Treemap|Mapa|Mapa coroplético|Mapa de formas|Azure Maps|Medidor|Tarjeta nueva|KPI|Segmentación|Tabla|Matriz|Script de R|Script de Python|Influenciadores clave|Árbol de descomposición|Narrativa inteligente|Métricas / Goals|Gantt preliminar|Informe paginado|Segmentación de botones|Segmentación de lista|Segmentación de entrada|Imagen|ArcGIS|Power Apps|Power Automate""".split("|")

LIMITS = {
    16: "Play y Size se extrapolan. Revisar la combinación de detalles, leyenda y eje de reproducción.",
    20: "muestra A no aporta ubicación geocodificable ni latitud/longitud.",
    21: "muestra A no aporta ubicación geocodificable ni latitud/longitud.",
    22: "Faltan región geográfica y TopoJSON apropiado para el modelo.",
    23: "Sin muestra del tipo o sus roles, y sin campos geográficos.",
    30: "El trazado requiere un entorno R configurado y permiso de scripts.",
    31: "El trazado requiere Python con matplotlib y permiso de scripts.",
    32: "Target y Explain provienen del mapeo sin medir de Binam Data.",
    33: "Analyze y Explain provienen del mapeo sin medir de Binam Data.",
    34: "Sin roles medidos ni narrativa generada.",
    35: "Falta conexión a un cuadro de mando de métricas.",
    36: "Sin tipo y roles medidos. Revisar tarea, inicio y fin.",
    37: "Falta informe paginado publicado y su asignación de parámetros.",
    39: "Values es una extrapolación del segmentador de botones.",
    40: "Values es una extrapolación del segmentador de botones.",
    41: "Usa el recurso registrado de muestra A en general.imageUrl.",
    42: "Sin muestra de roles, ni ubicación en muestra A, ni conexión ArcGIS.",
    43: "Falta aplicación publicada y muestra de los roles.",
    44: "Falta flujo configurado y muestra de los roles.",
}

FIELDS = {}

CONTAINER = {
    "title": {"show": "true", "text": None},
    "background": {"show": "true", "color": "#F0F4FA", "transparency": "0D"},
    "border": {"show": "true", "color": "#48658A"},
    "dropShadow": {"show": "true"},
}
CHART_FORMAT = {
    "cartesian": ("categoryAxis", "valueAxis", "legend", "dataPoint", "labels"),
    "categorical": ("legend", "labels", "dataPoint"),
}
NATIVE_FORMAT = (
    "categoryAxis", "valueAxis", "legend", "dataPoint", "labels", "lineStyles",
    "slices", "header", "columnHeaders", "grid", "subTotals", "values",
    "imageScaling", "categoryLabels", "accentBar", "fillCustom", "label",
    "layout", "outline", "padding", "spacing", "value",
)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def literal(value):
    return {"expr": {"Literal": {"Value": value}}}


def pbir_text(value):
    return "'" + value.replace("'", "''") + "'"


def identifier(label):
    return hashlib.sha256(label.encode("utf-8")).hexdigest()[:20]


def projection(key, role):
    kind, entity, prop = FIELDS[key]
    result = {
        "field": {kind: {"Expression": {"SourceRef": {"Entity": entity}}, "Property": prop}},
        "queryRef": f"{entity}.{prop}",
        "nativeQueryRef": prop,
    }
    if kind == "Column" and role in {"Category", "Series", "Group", "Rows", "Columns"}:
        result["active"] = True
    return result


def verified_fields(model):
    for kind, table, field in FIELDS.values():
        tmdl = (model / "definition/tables" / f"{table}.tmdl").read_text(encoding="utf-8-sig")
        key = re.escape(field)
        pattern = rf"(?im)^\t{kind} (?:'{key}'|{key})(?=\s|$)"
        if not re.search(pattern, tmdl):
            raise ValueError(f"Campo ausente en muestra A: {table}.{field}")


def desktop_samples(base):
    samples = defaultdict(list)
    for name in os.environ["BINAM_LAB_PROJECTS"].split(";"):
        for file in sorted((base / f"{name}.Report/definition/pages").glob("*/visuals/*/visual.json")):
            doc = read(file)
            visual = doc.get("visual", {})
            if "visualType" in visual:
                samples[visual["visualType"]].append(doc)
    return samples


def generic_format(samples, label):
    formats = {}
    for name, requested in CONTAINER.items():
        for prop, value in requested.items():
            observed = any(
                prop in item["properties"]
                for docs in samples.values() for doc in docs
                for item in doc["visual"].get("visualContainerObjects", {}).get(name, [])
            )
            # Incluye solamente claves observadas en un contenedor de Desktop.
            if not observed:
                continue
            if value is None:
                value = pbir_text(label)
            expr = literal(value)
            if value.startswith("#"):
                expr = {"solid": {"color": literal(pbir_text(value))}}
            formats.setdefault(name, [{"properties": {}}])[0]["properties"][prop] = expr
    return formats


def visual_format(samples, kind, index):
    groups = list(NATIVE_FORMAT)
    donors = list(samples[kind])
    if index <= 14 or index in (15, 16):
        donors += samples["clusteredColumnChart"]
        groups = CHART_FORMAT["cartesian"]
    elif 17 <= index <= 19:
        donors += samples["donutChart"]
        groups = CHART_FORMAT["categorical"]
    picked = {}
    for doc in donors:
        for single, items in doc["visual"].get("objects", {}).items():
            if single not in groups:
                continue
            for item in items:
                if item.get("selector") not in (None, {}):
                    continue
                for prop, value in item["properties"].items():
                    # Una propiedad animada, una medida o un selector podrían
                    # arrastrar una referencia ajena al nuevo objeto.
                    if "Literal" not in value.get("expr", {}) and "Literal" not in value.get("solid", {}).get("color", {}).get("expr", {}):
                        continue
                    picked.setdefault(single, {}).setdefault(prop, deepcopy(value))
    return {name: [{"properties": props}] for name, props in picked.items()}


def base_objects(samples, kind):
    if kind == "image":
        return next(
            {"general": deepcopy(doc["visual"]["objects"]["general"])}
            for doc in samples[kind]
            if "imageUrl" in doc["visual"].get("objects", {}).get("general", [{}])[0].get("properties", {})
        )
    if kind not in {"pythonVisual", "scriptVisual"}:
        return {}
    if kind == "pythonVisual":
        provider = "Python"
        source = 'import matplotlib.pyplot as plt\nplt.hist(dataset["Age"].dropna())\nplt.show()'
    else:
        provider = "R"
        source = 'hist(dataset$Age, main="Age", xlab="Age")'
    return {"script": [{"properties": {"provider": literal(pbir_text(provider)), "source": literal(pbir_text(source))}}]}


def update_notes(path):
    index_by_name = {name: i for i, name in enumerate(NOTE_VISUALS, 1)}
    original = path.read_bytes()
    newline = "\r\n" if b"\r\n" in original else "\n"
    lines = original.decode("utf-8").splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith("| Visual | visualType PBIR"))
    header = lines[start].split(" | laboratorio")[0].rstrip()
    if not header.endswith("|"):
        header += " |"
    lines[start] = header + " laboratorio |"
    lines[start + 1] = "|" + "---|" * 7
    for i in range(start + 2, len(lines)):
        if not lines[i].startswith("| "):
            break
        cells = lines[i].split("|")
        name = cells[1].strip()
        index = index_by_name.pop(name, None)
        value = "—"
        if index:
            suffix = " (tipo provisional)" if CASES[index - 1][0].endswith("*") else ""
            value = f"{index:02d} Datos / Formato{suffix}"
        lines[i] = "|".join(cells[:7]) + f"| {value} |"
    if index_by_name:
        raise ValueError(f"Filas ausentes en notes/64: {list(index_by_name)}")
    trail = newline if original.endswith(b"\n") else ""
    path.write_bytes((newline.join(lines) + trail).encode("utf-8"))


def generate(base, panel, project):
    if project.exists():
        raise FileExistsError(f"Usa un directorio de salida nuevo: {project}")
    names = dict((int(i), name) for i, name in re.findall(r"(?m)^(\d+)\. (.+)$", panel.read_text(encoding="utf-8-sig")))
    if set(names) != set(range(1, 46)) or len(CASES) != 44:
        raise ValueError("Se esperan 44 visuales y la entrada Obtener más objetos visuales")
    FIELDS.update(read(Path(os.environ["BINAM_LAB_FIELDS"])))
    sample = Path(os.environ["BINAM_LAB_SAMPLE_A_PBIP"])
    source_report = sample.with_suffix(".Report")
    source_model = sample.with_suffix(".SemanticModel")
    verified_fields(source_model)
    samples = desktop_samples(base)
    page_example = read(sorted((source_report / "definition/pages").glob("*/page.json"))[0])
    visual_schema = samples["cardVisual"][0]["$schema"]
    report = project / f"{TITLE}.Report"
    pages = report / "definition/pages"
    model = project / f"{TITLE}.SemanticModel"
    shutil.copytree(source_model, model)
    shutil.copytree(source_report / "StaticResources", report / "StaticResources")
    pages.parent.mkdir()
    shutil.copyfile(source_report / "definition/version.json", report / "definition/version.json")
    shutil.copyfile(base / ".gitignore", project / ".gitignore")
    manifest = read(sample)
    manifest["artifacts"][0]["report"]["path"] = report.name
    write(project / f"{TITLE}.pbip", manifest)
    reference = read(source_report / "definition.pbir")
    reference["datasetReference"]["byPath"]["path"] = f"../{model.name}"
    write(report / "definition.pbir", reference)
    report_doc = read(source_report / "definition/report.json")
    report_doc.pop("filterConfig", None)
    write(report / "definition/report.json", report_doc)
    metadata = read(source_report / "definition/pages/pages.json")
    order = []
    guide = [
        "Laboratorio de visuales PBIR para Desktop 2.160.1151.0",
        "88 páginas (44 pares). Cada página mide 1280 × 720 y contiene un objeto.",
        "Datos y Formato usan los mismos campos; Formato añade propiedades explícitas.",
        "Origen: muestra A guardado en tC y paneles.md. Tarjeta corresponde a cardVisual.",
        "El modelo, incluido cache.abf, se copia byte por byte. Se elimina el filtro global de muestra A.",
        "Los roles ausentes de las muestras se extrapolaron de notes/64, SPECS o visuales afines.",
        "Un tipo provisional requiere una muestra de Desktop. Los mapas pueden requerir habilitación.",
        "Las páginas de formato usan objetos internos del tipo o de una familia equivalente y formato del contenedor.",
        "Sombra queda pendiente, ya que las muestras de tC no contienen dropShadow.",
        "",
    ]
    ids = set()
    for index, (kind, spec) in enumerate(CASES, 1):
        provisional = kind.endswith("*")
        kind = kind.rstrip("*")
        roles = {role: keys.split(",") for role, keys in (item.split("=") for item in spec.split())}
        label = f"{index:02d} {names[index]}"
        observed = {
            role for doc in samples[kind]
            for role in doc["visual"].get("query", {}).get("queryState", {})
        }
        for variant in ("Datos", "Formato"):
            page_name = f"{label} · {variant}"
            page_id = identifier(f"page/{page_name}")
            visual_id = identifier(f"visual/{page_name}")
            assert page_id != visual_id and not ids & {page_id, visual_id}
            ids.update((page_id, visual_id))
            order.append(page_id)
            page = {"$schema": page_example["$schema"], "name": page_id, "displayName": page_name,
                    "displayOption": "FitToPage", "height": 720, "width": 1280}
            write(pages / page_id / "page.json", page)
            visual = {"visualType": kind, "drillFilterOtherVisuals": True}
            if roles:
                visual["query"] = {"queryState": {
                    role: {"projections": [projection(key, role) for key in keys]}
                    for role, keys in roles.items()
                }}
            objects = base_objects(samples, kind)
            if variant == "Formato":
                objects.update(visual_format(samples, kind, index))
                visual["visualContainerObjects"] = generic_format(samples, label)
            if objects:
                visual["objects"] = objects
            position = {"x": 96, "y": 60, "z": 0, "height": 600, "width": 1088, "tabOrder": 0}
            write(pages / page_id / "visuals" / visual_id / "visual.json",
                  {"$schema": visual_schema, "name": visual_id, "position": position, "visual": visual})
        guide.append(f"{label} · Datos / Formato — {kind}{' (provisional)' if provisional else ''}")
        for role, keys in roles.items():
            refs = ", ".join(".".join(FIELDS[key][1:]) for key in keys)
            evidence = "tC" if role in observed else ("nota 47" if index in (30, 31) else "sin muestra tC")
            guide.append(f"  {role}: {refs} [{evidence}]")
        if not roles:
            guide.append("  Sin proyecciones.")
        if index in LIMITS:
            guide.append(f"  {LIMITS[index]}")
        formats = list(visual.get("visualContainerObjects", {})) + list(objects)
        guide.append(f"  Formato: {', '.join(formats)}")
        guide.append("")
    metadata.update(pageOrder=order, activePageName=order[0])
    write(pages / "pages.json", metadata)
    (project / "LEEME.txt").write_text("\n".join(guide), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--desktop", type=Path, default=ROOT / "tC/desktop_pbip")
    parser.add_argument("--panel", type=Path, default=ROOT / "lab/paneles.md")
    parser.add_argument("--output", type=Path, default=ROOT / "labgen" / TITLE)
    parser.add_argument("--update-notes", type=Path)
    args = parser.parse_args()
    generate(args.desktop, args.panel, args.output)
    if args.update_notes:
        update_notes(args.update_notes)
