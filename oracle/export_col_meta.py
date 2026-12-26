"""Column metadata the model export lacks (kind data/calculated, engine data type, visibility, source column, expression),
read from the live engine and merged into the case file as `col_meta` (used by INFO.COLUMNS / INFO.VIEW.COLUMNS).

  uv run python oracle/export_col_meta.py <port> <catalog> "<path to dax-probe.dll>" [corpus/eval/adventureworks_sales.json]
"""
import json, pathlib, subprocess, sys

port, catalog, probe = sys.argv[1:4]
root = pathlib.Path(__file__).resolve().parent.parent
dst = pathlib.Path(sys.argv[4]) if len(sys.argv) > 4 else root / "corpus" / "eval" / "adventureworks_sales.json"


def q(dax):
    r = subprocess.run(["dotnet", probe, port, catalog, dax], capture_output=True, text=True, timeout=300, encoding="utf-8")
    return json.loads(r.stdout)


view = q('EVALUATE SELECTCOLUMNS(INFO.VIEW.COLUMNS(), "n", [Name], "t", [Table], "dt", [DataType], "h", [IsHidden], "ty", [Type], "sc", [SourceColumn], "ex", [Expression])')
cols = q('EVALUATE SELECTCOLUMNS(INFO.COLUMNS(), "tid", [TableID], "n", [ExplicitName], "edt", [ExplicitDataType], "sc", [SourceColumn])')
tabs = {t["[id]"]: t["[n]"] for t in q('EVALUATE SELECTCOLUMNS(INFO.TABLES(), "id", [ID], "n", [Name])')}
code = {(tabs[c["[tid]"]], c["[n]"]): c for c in cols}
kind = {"Data": 1, "Calculated": 2, "RowNumber": 3}
meta = {}
for v in view:
    if v["[ty]"] == "RowNumber":
        continue
    t, n = v["[t]"], v["[n]"]
    meta.setdefault(t, {})[n] = {"kind": kind[v["[ty]"]], "type_code": code[(t, n)]["[edt]"], "info_source": code[(t, n)]["[sc]"], "type_name": v["[dt]"], "hidden": v["[h]"], "source": v["[sc]"], "expr": v["[ex]"]}
j = json.loads(dst.read_text(encoding="utf-8"))
j["col_meta"] = meta
dst.write_text(json.dumps(j, ensure_ascii=False), encoding="utf-8")
print(sum(len(c) for c in meta.values()), "columns ->", dst)
