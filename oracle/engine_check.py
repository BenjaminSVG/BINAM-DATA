"""Compare a case's expected values (pbi2ppt oracle) with the REAL Analysis Services engine of an open Power BI Desktop.

Needs the pbix open in Desktop (its msmdsrv port is in %LOCALAPPDATA%\\Microsoft\\Power BI Desktop\\AnalysisServicesWorkspaces\\*\\Data\\msmdsrv.port.txt)
and the dax-probe build from the pbi2ppt repo.

  uv run python oracle/engine_check.py corpus/eval/adventureworks_sales.json <port> <catalog> "<path to dax-probe.dll>"
"""
import json, math, subprocess, sys

case, port, catalog, probe = sys.argv[1:5]
WRITE = "--write" in sys.argv[5:]  # replace oracle values that differ from the live engine with the engine's
d = json.load(open(case, encoding="utf-8"))


def q(dax):
    out = subprocess.run(["dotnet", probe, port, catalog, dax], capture_output=True, text=True, timeout=300)
    if out.returncode:
        raise RuntimeError(out.stderr[:300])
    return json.loads(out.stdout)


def close(a, b):
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-6)
    return str(a) == str(b)


names = [n for n, v in d["measures"].items() if "total" in v]
bad = []
checked = 0


def labels(prefix_rows, key_fmt):
    return [{(k[1:-1] if k.startswith("[") else k): v for k, v in r.items()} for r in prefix_rows]


# grand totals (one row, no grouping)
row = q("EVALUATE ROW(" + ",".join(f'"{n}",[{n}]' for n in names) + ")")[0]
row = {k.strip("[]"): v for k, v in row.items()}
for n in names:
    checked += 1
    if not close(d["measures"][n]["total"], row.get(n)):
        bad.append(f"total {n}: oracle={d['measures'][n]['total']} engine={row.get(n)}")
        d["measures"][n]["total"] = row.get(n)

# groups
for g, rows in d["grouped"].items():
    t, c = g.split("|")
    res = q(f"EVALUATE SUMMARIZECOLUMNS('{t}'[{c}], " + ",".join(f'"{n}",[{n}]' for n in names) + ")")
    eng = {}
    for r in res:
        r = {(k[1:-1] if k.startswith("[") else k): v for k, v in r.items()}
        eng[str(r.get(f"{t}[{c}]"))] = r
    for val, ms in rows.items():
        for n, exp in ms.items():
            checked += 1
            if not close(exp, eng.get(val, {}).get(n)):
                bad.append(f"{g}={val} {n}: oracle={exp} engine={eng.get(val, {}).get(n)}")
                ms[n] = eng.get(val, {}).get(n)
print(f"{case}: {len(bad)} / {checked} differ between pbi2ppt oracle and the live engine")
for b in bad[:20]:
    print("  ", b)
if WRITE:
    d["engine_verified"] = {"catalog": catalog, "checked": checked, "corrected": len(bad)}
    json.dump(d, open(case, "w", encoding="utf-8"), ensure_ascii=False)
    print("wrote engine values into", case)
