"""M library coverage: the engine's own function list (private/m_catalog.json, from `#shared` via oracle/m_probe.ps1) vs names implemented in pq_m.
  uv run python oracle/m_coverage.py [group]"""
import json, re, sys, pathlib, collections
root = pathlib.Path(__file__).resolve().parent.parent
have = set()
for f in (root / "crates" / "pq_m" / "src").glob("lib_*.rs"):
    m = re.search(r"NAMES: &\[&str\] = &\[(.*?)\];", f.read_text(encoding="utf-8"), re.S)
    have |= set(re.findall(r'"([A-Za-z0-9.]+)"', m.group(1)))
cat = json.loads((root / "private" / "m_catalog.json").read_text(encoding="utf-8"))
funcs = [c for c in cat if "req" in c]
miss = [c for c in funcs if c["n"] not in have]
print(f"{len(funcs) - len(miss)} / {len(funcs)} library functions implemented")
print("missing by group:", dict(collections.Counter(c["n"].split(".")[0] for c in miss).most_common()))
g = sys.argv[1] if len(sys.argv) > 1 else None
if g:
    print(" ".join(f'{c["n"]}/{c["req"]}' for c in miss if c["n"].startswith(g + ".")))
