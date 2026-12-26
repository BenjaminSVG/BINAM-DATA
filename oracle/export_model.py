import os
"""Exporta el modelo de cada .pbix del corpus a JSON usando la librería abierta pbixray (oráculo de lectura del DataModel).
uv run --with pbixray==0.15.5 python oracle/export_model.py"""
import csv, json, pathlib
from pbixray import PBIXRay
ROOT = os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
out = pathlib.Path("corpus/models")
def rows(df): return json.loads(df.to_json(orient="records", date_format="iso"))
for r in csv.DictReader(open("corpus/manifest.csv")):
    if not r["file"].endswith(".pbix"): continue
    m = PBIXRay(ROOT + r["file"])
    d = {"file": r["file"], "tables": sorted(m.tables.tolist()), "statistics": rows(m.statistics),
         "schema": rows(m.schema), "relationships": rows(m.relationships), "dax_measures": rows(m.dax_measures),
         "dax_tables": rows(m.dax_tables), "dax_columns": rows(m.dax_columns)}
    name = pathlib.Path(r["file"]).stem.replace(" ", "_")
    (out / f"{name}.json").write_text(json.dumps(d, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{r['file']:45} tables={len(d['tables'])} measures={len(d['dax_measures'])} rel={len(d['relationships'])}")
