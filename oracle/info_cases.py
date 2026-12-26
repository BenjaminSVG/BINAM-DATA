"""INFO.* DAX functions: columns (names, order, .NET type) and rows the live engine returns for every INFO function it lists.

  uv run python oracle/info_cases.py <port> <catalog>      (builds oracle/probecols the first time)   ->  corpus/eval/adventureworks_info.json
"""
import json, pathlib, subprocess, sys

port, catalog = sys.argv[1:3]
root = pathlib.Path(__file__).resolve().parent
dll = root / "probecols" / "out" / "probecols.dll"
if not dll.exists():
    subprocess.run(["dotnet", "build", "-c", "Release", "-o", "out"], cwd=root / "probecols", check=True, capture_output=True)
eng = json.load(open(root.parent / "corpus" / "eval" / "engine_functions.json", encoding="utf-8"))
names = sorted(r["[n]"] for r in eng if r["[n]"].startswith("INFO."))
out = subprocess.run(["dotnet", str(dll), port, catalog] + [f"EVALUATE {n}()" for n in names], capture_output=True, text=True, timeout=1800, encoding="utf-8")
res = {}
for n, line in zip(names, out.stdout.splitlines()):
    d = json.loads(line)
    res[n] = {"error": d["err"]} if "err" in d else {"columns": d["cols"], "types": d["types"], "rows": d["rows"], "total": d["n"]}
dst = root.parent / "corpus" / "eval" / "adventureworks_info.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (probecols), AdventureWorks Sales", "functions": res}, ensure_ascii=False), encoding="utf-8")
print(len(res), "INFO functions,", sum("error" in v for v in res.values()), "engine errors")
