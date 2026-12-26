"""Model metadata the Binam Data model does not store (hierarchies, levels, partitions, data sources, expressions, KPIs, annotations),
taken from the engine rows of oracle/info_cases.py and merged into the case file as `info_meta` (read by INFO.* in dax_eval/src/info.rs).
Each INFO function maps to a list of rows {column: value}; ID columns are dropped (regenerated) and the ones that point at another
object become names: "@t:Table", "@c:Table|Column", "@m:Measure", "@h:Table|Hierarchy".

  uv run python oracle/export_info_meta.py [corpus/eval/adventureworks_info.json] [corpus/eval/adventureworks_sales.json]
"""
import json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
src = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else root / "corpus" / "eval" / "adventureworks_info.json"
dst = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else root / "corpus" / "eval" / "adventureworks_sales.json"
fns = json.loads(src.read_text(encoding="utf-8"))["functions"]


def rows(name):
    f = fns["INFO." + name]
    cols = [c.strip("[]") for c in f["columns"]]
    return [dict(zip(cols, r)) for r in f["rows"]]


tables = {r["ID"]: r["Name"] for r in rows("TABLES")}
cols = {r["ID"]: f'{tables[r["TableID"]]}|{r["ExplicitName"]}' for r in rows("COLUMNS")}
measures = {r["ID"]: r["Name"] for r in rows("MEASURES")}
hiers = {r["ID"]: f'{tables[r["TableID"]]}|{r["Name"]}' for r in rows("HIERARCHIES")}
objtype = {1: None, 3: ("@t:", tables), 4: ("@c:", cols), 8: ("@m:", measures), 9: ("@h:", hiers)}
refs = {"TableID": ("@t:", tables), "ColumnID": ("@c:", cols), "MeasureID": ("@m:", measures), "HierarchyID": ("@h:", hiers), "ParameterValuesColumnID": ("@c:", cols)}

out = {}
for name in ["HIERARCHIES", "LEVELS", "PARTITIONS", "DATASOURCES", "EXPRESSIONS", "KPIS", "ANNOTATIONS"]:
    res = []
    for r in rows(name):
        d = {}
        for k, v in r.items():
            if k == "ID" or v is None:
                continue
            if name == "ANNOTATIONS" and k == "ObjectID":
                t = objtype.get(r["ObjectType"])
                d[k] = t[0] + t[1][v] if t else v
            elif k in refs and v in refs[k][1]:
                d[k] = refs[k][0] + refs[k][1][v]
            elif k.endswith("StorageID"):
                continue
            else:
                d[k] = v
        res.append(d)
    out[name] = res
j = json.loads(dst.read_text(encoding="utf-8"))
j["info_meta"] = out
dst.write_text(json.dumps(j, ensure_ascii=False), encoding="utf-8")
print({k: len(v) for k, v in out.items()}, "->", dst)
