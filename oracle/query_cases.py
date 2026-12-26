"""Engine-verified DAX *queries* (DEFINE / EVALUATE / ORDER BY / START AT): ordered rows and engine-style column names.

  uv run python oracle/query_cases.py <port> <catalog> "<path to dax-probe.dll>"   ->  corpus/eval/adventureworks_queries.json
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]
Q = [
    "EVALUATE VALUES('Date'[Year]) ORDER BY 'Date'[Year]",
    "EVALUATE VALUES('Date'[Year]) ORDER BY 'Date'[Year] DESC",
    "EVALUATE VALUES('Date'[Year]) ORDER BY 'Date'[Year] START AT 2019",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount])) ORDER BY [s] DESC",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount])) ORDER BY Product[Category]",
    "DEFINE MEASURE Sales[Total] = SUM(Sales[Extended Amount]) EVALUATE SUMMARIZECOLUMNS(Product[Category], \"t\", [Total]) ORDER BY [t] DESC",
    "DEFINE MEASURE Sales[Total] = SUM(Sales[Extended Amount]) MEASURE Sales[Double] = [Total] * 2 EVALUATE SUMMARIZECOLUMNS('Date'[Year], \"d\", [Double]) ORDER BY 'Date'[Year]",
    "DEFINE VAR y = 2019 EVALUATE FILTER(VALUES('Date'[Year]), 'Date'[Year] >= y) ORDER BY 'Date'[Year]",
    "EVALUATE ROW(\"a\", 1, \"b\", \"x\")",
    "EVALUATE TOPN(3, SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount])), [s], DESC) ORDER BY [s] DESC",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Customer[Country-Region], \"n\", COUNTROWS(Sales)) ORDER BY Product[Category], Customer[Country-Region] DESC",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Customer[Country-Region], \"n\", COUNTROWS(Sales)) ORDER BY Product[Category], Customer[Country-Region] START AT \"Bikes\", \"France\"",
    "EVALUATE FILTER(ALL(Product[Color]), Product[Color] <> \"Red\") ORDER BY Product[Color]",
    "EVALUATE SELECTCOLUMNS(FILTER(Product, Product[List Price] > 3000), \"p\", Product[Product], \"price\", Product[List Price]) ORDER BY [price] DESC, [p]",
    "EVALUATE ADDCOLUMNS(VALUES(Product[Category]), \"n\", CALCULATE(COUNTROWS(Sales))) ORDER BY Product[Category]",
    "EVALUATE DISTINCT(Customer[Country-Region]) ORDER BY Customer[Country-Region]",
    "EVALUATE GENERATESERIES(1, 5) ORDER BY [Value] DESC",
    "EVALUATE CALENDAR(DATE(2024,1,30), DATE(2024,2,2)) ORDER BY [Date] DESC",
]
out = []
for q in Q:
    r = subprocess.run(["dotnet", probe, port, catalog, q], capture_output=True, text=True, timeout=300)
    if r.returncode or not r.stdout.strip().startswith("["):
        out.append({"query": q, "error": (r.stderr or r.stdout).strip()[-160:]})
        continue
    rows = json.loads(r.stdout)
    cols = list(rows[0].keys()) if rows else []
    out.append({"query": q, "columns": cols, "rows": [[x[c] for c in cols] for x in rows[:500]], "total": len(rows)})
dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval" / "adventureworks_queries.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe)", "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(out), "queries,", sum("error" in o for o in out), "engine errors")
