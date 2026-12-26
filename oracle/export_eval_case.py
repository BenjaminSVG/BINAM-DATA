"""Export tables + relationships + expected measure values (grand total and grouped by one column) for the Rust DAX evaluator.
Oracle: pbi2ppt's evaluator, itself validated against the live Analysis Services engine (tools/validate_*.py, golden suite).

  cd "<powerbi to powerpoint>" && uv run python "<pbi-rs>/oracle/export_eval_case.py" "samples/pbix/Corporate Spend.pbix" <pbi-rs>/corpus/eval/corporate_spend.json
"""
import json, math, sys, pathlib
import pandas as pd
from pbi2ppt.dax import load_model, Ctx


def cell(v):
    if v is None or (isinstance(v, float) and math.isnan(v)) or v is pd.NaT or v is pd.NA:
        return None
    if isinstance(v, pd.Timestamp):
        return {"date": v.isoformat()}
    if hasattr(v, "item"):
        v = v.item()
    return v


src, dst = sys.argv[1], pathlib.Path(sys.argv[2])
m = load_model(src)
tables = {}
for t, df in m.tables.items():
    tables[t] = {"columns": [{"name": c, "dtype": str(df[c].dtype), "values": [cell(x) for x in df[c].tolist()]} for c in df.columns]}
expected = {}
for name, (home, expr) in m.measures.items():
    try:
        v = m.measure(name, Ctx())
        expected[name] = {"home": home, "expression": expr, "total": cell(v) if not isinstance(v, (list, dict)) else str(v)}
    except Exception as e:  # noqa: BLE001 - oracle limits are recorded, not hidden
        expected[name] = {"home": home, "expression": expr, "oracle_error": f"{type(e).__name__}: {str(e)[:120]}"}
def pick_groups():
    """Up to two string columns on the 'one' side of a relationship with 2..12 distinct values."""
    out = []
    for r in m.all_rels:
        t, c = r["to"]
        df = m.tables.get(t)
        if df is None:
            continue
        for col in df.columns:
            if str(df[col].dtype) in ("string", "object") and 2 <= df[col].nunique() <= 12 and (t, col) not in out:
                out.append((t, col))
                break
        if len(out) == 2:
            break
    return out


grouped = {}
from pbi2ppt.query import run_query
names = [n for n, v in expected.items() if "total" in v]
for g in pick_groups():
    try:
        df = run_query(m, [g], names)
        grouped[f"{g[0]}|{g[1]}"] = {str(r[g[1]]): {n: cell(r[n]) for n in names if n in df.columns} for _, r in df.iterrows()}
    except Exception as e:  # noqa: BLE001
        grouped[f"{g[0]}|{g[1]}"] = {}
        print("group failed", g, str(e)[:100])
dst.parent.mkdir(parents=True, exist_ok=True)
dst.write_text(json.dumps({"source": src, "tables": tables, "relationships": m.all_rels, "measures": expected, "grouped": grouped, "calc_groups": m.calc_groups}, ensure_ascii=False, default=str), encoding="utf-8")
ok = sum("total" in v for v in expected.values())
print(f"{src}: {len(tables)} tables, {len(expected)} measures, {ok} evaluated by oracle, {dst.stat().st_size // 1024} KB")
for n, v in expected.items():
    print(f"  {n:38} {v.get('total', v.get('oracle_error'))!s:30.30}  {v['expression'][:60]!r}")
