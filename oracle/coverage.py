"""DAX function coverage: functions the live engine reports (INFO.FUNCTIONS) vs names implemented in crates/*/src.
  dotnet dax-probe.dll <port> <catalog> 'EVALUATE SELECTCOLUMNS(INFO.FUNCTIONS(), "n", [FUNCTION_NAME], "o", [ORIGIN], "l", [LIBRARY_NAME], "i", [INTERFACE_NAME])' > corpus/eval/engine_functions.json
  uv run python oracle/coverage.py
"""
import json, re, pathlib, collections
eng = {r["[n]"].upper(): (r["[l]"], r["[i]"]) for r in json.load(open("corpus/eval/engine_functions.json", encoding="utf-8"))}
src = "".join(p.read_text(encoding="utf-8") for p in pathlib.Path("crates").glob("*/src/*.rs"))
names = set(re.findall(r'"([A-Z][A-Z0-9._]{1,30})"', src))
have = {n for n in eng if n in names}
print(f"engine functions: {len(eng)}   implemented in Binam Data: {len(have)} ({100*len(have)//len(eng)} %)")
by = collections.defaultdict(lambda: [0, 0])
for n, (lib, _) in eng.items():
    by[lib][0] += 1
    by[lib][1] += n in have
for lib, (t, h) in sorted(by.items(), key=lambda x: -x[1][0]):
    print(f"  {lib or '?':22} {h:3}/{t:3}")
missing = sorted(set(eng) - have)
print("\nmissing:", ", ".join(missing))
