"""Differential fuzz of scalar DAX functions with edge-case arguments (blank, negative, empty text, huge, bool, dates) answered
by the live Desktop engine -> corpus/eval/edge_cases.json (replayed by crates/dax_eval/tests/edge.rs).
usage: uv run python oracle/edge_cases.py <port> <catalog>"""
import os
import json, subprocess, sys, pathlib, itertools, random
port, cat = sys.argv[1], sys.argv[2]
probe = os.environ["BINAM_DAX_PROBE"]
random.seed(7)
E = ["BLANK()", "0", "-1", "0.5", "2", "10", "-2.5", "1E+300", '""', '"abc"', '" a b "', '"12.5"', "TRUE()", "FALSE()", "DATE(2024,2,29)", "DATE(1999,12,31)+TIME(13,45,10)"]
N = ["BLANK()", "0", "-1", "0.5", "2", "7", "-2.5", "100", "1E+300", "TRUE()"]
S = ['BLANK()', '""', '"abc"', '" a b "', '"Hello, World"', '"12"', '"ñandú"']
U1 = ["ABS", "SIGN", "SQRT", "EXP", "LN", "LOG10", "INT", "TRUNC", "FACT", "ISBLANK", "ISNUMBER", "ISTEXT", "ISLOGICAL", "NOT", "LEN", "UPPER", "LOWER", "TRIM", "VALUE", "UNICODE", "UNICHAR", "CEILING", "FLOOR", "ROUND", "YEAR", "MONTH", "DAY", "HOUR", "MINUTE", "SECOND", "QUARTER", "WEEKDAY", "EOMONTH", "FORMAT", "TIMEVALUE", "DATEVALUE", "ISEVEN", "ISODD", "RADIANS", "DEGREES", "SIN", "COS", "TAN", "ATAN", "ASIN", "ACOS", "SINH", "CLEAN", "CONVERT", "CURRENCY", "DOUBLE", "BOOLEAN", "STRING"]
U1 = [f for f in U1 if f not in ("ROUND", "CEILING", "FLOOR", "EOMONTH", "FORMAT", "CONVERT", "WEEKDAY", "UNICHAR")] + ["UNICHAR"]
B2 = ["ROUND", "MOD", "POWER", "DIVIDE", "QUOTIENT", "LEFT", "RIGHT", "FIND", "SEARCH", "REPT", "CONCATENATE", "EXACT", "FIXED", "EDATE", "EOMONTH", "COMBIN", "PERMUT", "GCD", "LCM", "MROUND", "FLOOR", "CEILING", "ROUNDUP", "ROUNDDOWN", "LOG", "ATAN2", "WEEKDAY", "TRUNC", "AND", "OR", "XOR", "IFERROR", "COALESCE", "MIN", "MAX", "SUBSTITUTE", "YEARFRAC", "DATEDIFF"]
T3 = ["MID", "SUBSTITUTE", "DATE", "IF", "DIVIDE", "ROUND", "REPLACE", "SEARCH", "FIND", "FIXED", "TIME", "COALESCE", "SWITCH"]
cases = []
for f in U1:
    for a in E: cases.append(f"{f}({a})")
for f in B2:
    if f == "DATEDIFF":
        for a in ["DATE(2024,1,31)", "DATE(2023,12,31)", "BLANK()"]:
            for b in ["DATE(2024,3,1)", "DATE(2023,1,1)", "BLANK()"]:
                for u in ["DAY", "MONTH", "YEAR", "QUARTER", "WEEK", "HOUR"]: cases.append(f"DATEDIFF({a}, {b}, {u})")
        continue
    pool = S + N if f in ("LEFT", "RIGHT", "FIND", "SEARCH", "REPT", "CONCATENATE", "EXACT", "SUBSTITUTE") else E
    for a, b in itertools.product(pool, pool): cases.append(f"{f}({a}, {b})")
for f in T3:
    pool = E + S
    combos = [(random.choice(pool), random.choice(pool), random.choice(pool)) for _ in range(120)]
    for a, b, c in combos:
        if f == "TIME": a, b, c = (random.choice(N) for _ in range(3))
        if f == "DATE": a, b, c = (random.choice(N) for _ in range(3))
        cases.append(f"{f}({a}, {b}, {c})")
cases = list(dict.fromkeys(cases))
out, CH = [], 40
def one(e):
    r1 = subprocess.run([probe, port, cat, f'EVALUATE ROW("v",IFERROR({e},"<<ERR>>"))'], capture_output=True, text=True, encoding="utf-8")
    try: return json.loads(r1.stdout)[0]["[v]"]
    except Exception: return "<<ERR>>"
for i in range(0, len(cases), CH):
    chunk = cases[i:i + CH]
    dax = "EVALUATE ROW(" + ",".join(f'"c{j}",IFERROR({e},"<<ERR>>")' for j, e in enumerate(chunk)) + ")"
    r = subprocess.run([probe, port, cat, dax], capture_output=True, text=True, encoding="utf-8")
    try:
        row = json.loads(r.stdout)[0]
        out += [(e, row[f"[c{j}]"]) for j, e in enumerate(chunk)]
    except Exception:
        out += [(e, one(e)) for e in chunk]
res = [({"expr": e, "error": True} if v == "<<ERR>>" else {"expr": e, "value": v}) for e, v in out]
dst = pathlib.Path(__file__).parent.parent / "corpus/eval/edge_cases.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop AS (dax-probe)", "cases": res}, indent=0, ensure_ascii=False), encoding="utf-8")
print(len(res), "cases;", sum("error" in c for c in res), "errors")
