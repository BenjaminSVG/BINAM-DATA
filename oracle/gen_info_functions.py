"""INFO.FUNCTIONS is model-independent engine metadata (one row per DAX function). Reads it from the live engine and writes
  - crates/dax_eval/src/info_functions.json  (rows in the engine's column order; embedded by info.rs)
  - the INFO.FUNCTIONS entry of corpus/eval/adventureworks_info.json (so tests/m10.rs compares it)

  uv run python oracle/gen_info_functions.py <port> <catalog>      (builds oracle/probecols the first time)
"""
import json, pathlib, subprocess, sys

port, catalog = sys.argv[1:3]
root = pathlib.Path(__file__).resolve().parent
dll = root / "probecols" / "out" / "probecols.dll"
if not dll.exists():
    subprocess.run(["dotnet", "build", "-c", "Release", "-o", "out"], cwd=root / "probecols", check=True, capture_output=True)
out = subprocess.run(["dotnet", str(dll), port, catalog, "EVALUATE INFO.FUNCTIONS()"], capture_output=True, text=True, timeout=600, encoding="utf-8")
d = json.loads(out.stdout.splitlines()[0])
rows = sorted(d["rows"], key=lambda r: r[0])
# the descriptions are Microsoft's text: the embedded copy keeps names, categories and flags only (clean-room); the corpus copy keeps everything
shipped = [[r[0], None] + r[2:] for r in rows]
(root.parent / "crates" / "dax_eval" / "src" / "info_functions.json").write_text(json.dumps(shipped, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
p = root.parent / "corpus" / "eval" / "adventureworks_info.json"
j = json.loads(p.read_text(encoding="utf-8"))
j["functions"]["INFO.FUNCTIONS"] = {"columns": d["cols"], "types": d["types"], "rows": rows, "total": d["n"]}
p.write_text(json.dumps(j, ensure_ascii=False), encoding="utf-8")
print(d["n"], "functions")
