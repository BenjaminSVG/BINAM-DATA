"""Genera fixtures para crates/pbi_formats/tests/datamodel_*.rs a partir de muestras .pbix (solo herramienta de desarrollo,
puente con pbixray 0.15.5, MIT; la app final no usa Python):
  out/pbix_dm/<Nombre>.abf   DataModel ya descomprimido (ABF)
  out/pbix_dm/<Nombre>.json  tablas y celdas segun pbixray (golden)
Uso: uv run --with pbixray==0.15.5 python oracle/pbix_golden.py [muestra.pbix ...]
Sin argumentos usa las muestras del proyecto hermano powerbi-to-powerpoint/samples."""
import sys, json, math, decimal, pathlib
import pandas as pd
import numpy as np
from pbixray import PBIXRay
from pbixray.loader import DataModelLoader

ROOT = pathlib.Path(__file__).resolve().parent.parent
SAMPLES = ROOT.parent / "powerbi-to-powerpoint" / "samples"
DEFAULT = ["pbix/Power BI Visuals", "pbix/Revenue Opportunities", "new/Supply Chain Sample", "pbix/Corporate Spend",
           "pbix/Regional Sales Sample", "new/Store Sales"]
OUT = ROOT / "out" / "pbix_dm"
OUT.mkdir(parents=True, exist_ok=True)
EP = pd.Timestamp("1899-12-30")

def cell(v):
    if v is None or v is pd.NaT: return None
    if isinstance(v, float) and math.isnan(v): return None
    if isinstance(v, pd.Timestamp): return {"d": (v - EP) / pd.Timedelta(days=1)}
    if isinstance(v, (bytes, bytearray)): return {"bytes": len(v)}
    if isinstance(v, decimal.Decimal): return {"dec": str(v)}
    if isinstance(v, (bool, np.bool_)): return bool(v)
    if isinstance(v, np.integer): return int(v)
    if isinstance(v, np.floating): return None if np.isnan(v) else float(v)
    try:
        if pd.isna(v): return None
    except (TypeError, ValueError): pass
    return v

def run(path, name):
    DM = DataModelLoader(str(path)).data_model
    (OUT / f"{name}.abf").write_bytes(bytes(DM.decompressed_data))
    m = PBIXRay(str(path))
    res = {"tables": {}}
    for t in sorted(m.tables.tolist()):
        try: df = m.get_table(t)
        except Exception as e:
            res["tables"][t] = {"error": str(e)[:200]}; continue
        res["tables"][t] = {"rows": len(df), "columns": {c: [cell(v) for v in df[c].tolist()] for c in df.columns}}
    (OUT / f"{name}.json").write_text(json.dumps(res, ensure_ascii=False), encoding="utf-8")
    print(name, {t: v.get("rows", v.get("error")) for t, v in list(res["tables"].items())[:6]})

args = sys.argv[1:] or [str(SAMPLES / (n + ".pbix")) for n in DEFAULT]
for a in args:
    p = pathlib.Path(a); run(p, p.stem.replace(" ", "_"))
