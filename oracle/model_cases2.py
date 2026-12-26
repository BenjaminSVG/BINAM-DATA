"""Second batch of engine-verified DAX cases on AdventureWorks (open in Power BI Desktop): time intelligence, statistics, table functions.

  uv run python oracle/model_cases2.py <port> <catalog> "<path to dax-probe.dll>"

Writes corpus/eval/adventureworks_exprs2.json (scalar results via ROW) and corpus/eval/adventureworks_tables.json (EVALUATE <table> results).
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]

# ---- time intelligence: min / max / count of the date set a function returns, under two outer contexts
CONTEXTS = {
    "y2019": "CALCULATE({inner}, 'Date'[Year] = 2019)",
    "range": "CALCULATE({inner}, DATESBETWEEN('Date'[Date], DATE(2019,2,10), DATE(2019,4,20)))",
}
SETS = [
    "DATEADD('Date'[Date], -1, YEAR)", "DATEADD('Date'[Date], 1, MONTH)", "DATEADD('Date'[Date], -1, QUARTER)", "DATEADD('Date'[Date], -7, DAY)", "DATEADD('Date'[Date], 2, YEAR)",
    "PARALLELPERIOD('Date'[Date], -1, YEAR)", "PARALLELPERIOD('Date'[Date], 1, QUARTER)", "PARALLELPERIOD('Date'[Date], -2, MONTH)",
    "DATESINPERIOD('Date'[Date], DATE(2019,6,15), -3, MONTH)", "DATESINPERIOD('Date'[Date], DATE(2019,6,15), 10, DAY)", "DATESINPERIOD('Date'[Date], DATE(2019,6,15), 1, YEAR)",
    "PREVIOUSMONTH('Date'[Date])", "NEXTMONTH('Date'[Date])", "PREVIOUSQUARTER('Date'[Date])", "NEXTQUARTER('Date'[Date])", "PREVIOUSYEAR('Date'[Date])", "NEXTYEAR('Date'[Date])", "PREVIOUSDAY('Date'[Date])", "NEXTDAY('Date'[Date])",
    "DATESBETWEEN('Date'[Date], DATE(2019,3,1), DATE(2019,5,15))",
    "FIRSTDATE('Date'[Date])", "LASTDATE('Date'[Date])",
    "STARTOFMONTH('Date'[Date])", "ENDOFMONTH('Date'[Date])", "STARTOFQUARTER('Date'[Date])", "ENDOFQUARTER('Date'[Date])", "STARTOFYEAR('Date'[Date])", "ENDOFYEAR('Date'[Date])",
    "DATESYTD('Date'[Date])", "DATESQTD('Date'[Date])", "DATESMTD('Date'[Date])", "SAMEPERIODLASTYEAR('Date'[Date])",
    "DATESYTD('Date'[Date], \"6/30\")",
]
cases = []
for s in SETS:
    for cname, tmpl in CONTEXTS.items():
        for agg in ("COUNTROWS(VALUES('Date'[Date]))", "MINX(VALUES('Date'[Date]), 'Date'[Date])", "MAXX(VALUES('Date'[Date]), 'Date'[Date])"):
            inner = f"CALCULATE({agg}, {s})"
            cases.append(tmpl.format(inner=inner))
# time-intelligence totals over the fact table
cases += [
    "CALCULATE(TOTALQTD(SUM(Sales[Extended Amount]), 'Date'[Date]), 'Date'[Year] = 2019, 'Date'[Month] = DATE(2019,5,1))",
    "CALCULATE(TOTALMTD(SUM(Sales[Extended Amount]), 'Date'[Date]), DATESBETWEEN('Date'[Date], DATE(2019,5,1), DATE(2019,5,20)))",
    "CALCULATE(TOTALYTD(SUM(Sales[Extended Amount]), 'Date'[Date], \"6/30\"), 'Date'[Year] = 2019)",
    "CALCULATE(SUM(Sales[Extended Amount]), DATEADD('Date'[Date], -1, YEAR), 'Date'[Year] = 2020)",
    "CALCULATE(CALCULATE(SUM(Sales[Extended Amount]), DATEADD('Date'[Date], -1, YEAR)), 'Date'[Year] = 2020)",
    "CALCULATE(CALCULATE(SUM(Sales[Extended Amount]), PARALLELPERIOD('Date'[Date], -1, YEAR)), 'Date'[Year] = 2020)",
    "CALCULATE(CALCULATE(SUM(Sales[Extended Amount]), PREVIOUSMONTH('Date'[Date])), 'Date'[Year] = 2020, 'Date'[Mth of year] = 6)",
    "CALCULATE(CALCULATE(SUM(Sales[Extended Amount]), DATESINPERIOD('Date'[Date], MAX('Date'[Date]), -3, MONTH)), 'Date'[Year] = 2020)",
]
# ---- statistics, text aggregation, misc scalar functions with tables
cases += [
    "MEDIAN(Sales[Unit Price])", "MEDIANX(Product, Product[List Price])", "STDEV.S(Sales[Unit Price])", "STDEV.P(Sales[Unit Price])", "VAR.S(Sales[Unit Price])", "VAR.P(Sales[Unit Price])",
    "STDEVX.S(Product, Product[List Price])", "STDEVX.P(Product, Product[List Price])", "VARX.S(Product, Product[List Price])", "VARX.P(Product, Product[List Price])",
    "PERCENTILE.INC(Sales[Unit Price], 0.9)", "PERCENTILE.EXC(Sales[Unit Price], 0.9)", "PERCENTILEX.INC(Product, Product[List Price], 0.25)", "PERCENTILEX.EXC(Product, Product[List Price], 0.25)",
    "GEOMEAN(Product[List Price])", "GEOMEANX(Product, Product[List Price])", "PRODUCT(Customer[CustomerKey]) * 0", "PRODUCTX(GENERATESERIES(1, 5), [Value])",
    "CONCATENATEX(VALUES(Product[Category]), Product[Category], \", \", Product[Category])", "CONCATENATEX(VALUES(Product[Category]), Product[Category], \"|\", Product[Category], DESC)",
    "CONCATENATEX(GENERATESERIES(1, 4), [Value], \"-\")",
    "COUNTBLANK(Product[Color])", "COUNTBLANK(Product[Model])", "ISEMPTY(FILTER(Product, Product[List Price] > 1000000))", "ISEMPTY(Product)",
    "CONTAINS(Product, Product[Color], \"Red\")", "CONTAINS(Product, Product[Color], \"Red\", Product[Category], \"Bikes\")", "CONTAINS(Product, Product[Color], \"Nope\")",
    "FIRSTNONBLANK('Date'[Year], CALCULATE(COUNTROWS(Sales)))", "LASTNONBLANK('Date'[Year], CALCULATE(COUNTROWS(Sales)))",
    "MAXX(FIRSTNONBLANK('Date'[Date], CALCULATE(COUNTROWS(Sales))), 'Date'[Date])", "MINX(LASTNONBLANK('Date'[Date], CALCULATE(COUNTROWS(Sales))), 'Date'[Date])",
    "COUNTROWS(CROSSJOIN(VALUES(Product[Category]), VALUES('Sales Territory'[Group])))",
    "COUNTROWS(GENERATE(VALUES(Product[Category]), VALUES(Product[Color])))",
    "COUNTROWS(GENERATE(VALUES(Product[Category]), FILTER(VALUES(Product[Color]), CALCULATE(COUNTROWS(Sales)) > 0)))",
    "COUNTROWS(EXCEPT(VALUES(Product[Color]), FILTER(VALUES(Product[Color]), Product[Color] = \"Red\")))",
    "COUNTROWS(INTERSECT(VALUES(Product[Color]), FILTER(VALUES(Product[Color]), Product[Color] IN {\"Red\", \"Blue\", \"Zzz\"})))",
    "COUNTROWS(SUMMARIZE(Sales, Product[Category]))", "COUNTROWS(SUMMARIZE(Sales, Product[Category], Customer[Country-Region]))",
    "COUNTROWS(SUMMARIZECOLUMNS(Product[Category], Customer[Country-Region]))",
    "SUMX(SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount])), [s])",
    "MAXX(SUMMARIZE(Sales, Product[Category], \"q\", SUM(Sales[Order Quantity (base)])), [q])",
    "COUNTROWS(DATATABLE(\"a\", INTEGER, \"b\", STRING, {{1, \"x\"}, {2, \"y\"}, {3, \"z\"}}))",
    "SUMX(DATATABLE(\"a\", INTEGER, \"b\", STRING, {{1, \"x\"}, {2, \"y\"}, {3, \"z\"}}), [a])",
    "VAR t = FILTER(ALL(Product), Product[List Price] > 1000) RETURN COUNTROWS(t)",
    "VAR t = VALUES(Product[Category]) RETURN SUMX(t, 1)",
    "VAR t = ADDCOLUMNS(VALUES(Product[Category]), \"s\", CALCULATE(SUM(Sales[Extended Amount]))) RETURN MAXX(t, [s])",
    "VAR t = SUMMARIZE(Sales, Product[Category]) VAR n = COUNTROWS(t) RETURN n * 10",
    "VAR x = SUM(Sales[Extended Amount]) VAR t = FILTER(VALUES(Product[Color]), CALCULATE(SUM(Sales[Extended Amount])) > x / 10) RETURN COUNTROWS(t)",
    "SUMX(Product, COUNTROWS(FILTER(Product, Product[List Price] > EARLIER(Product[List Price]))))",
    "SUMX(Product, COUNTROWS(FILTER(ALL(Product[Color]), Product[Color] = EARLIER(Product[Color]))))",
    "MAXX(FILTER(Product, Product[Color] = \"Red\"), Product[List Price])",
    "ISCROSSFILTERED(Product[Color])", "CALCULATE(ISCROSSFILTERED(Product[Color]), Product[Color] = \"Red\")", "CALCULATE(ISCROSSFILTERED(Sales[ProductKey]), Product[Color] = \"Red\")",
    "HASONEFILTER(Product[Color])", "CALCULATE(HASONEFILTER(Product[Color]), Product[Color] = \"Red\")",
    "CALCULATE(ISFILTERED(Product), Product[Color] = \"Red\")",
    "YEAR(TODAY()) > 2000", "TODAY() = INT(NOW())",
    "COUNTROWS(ALLNOBLANKROW(Product[Color]))",
    "COUNTROWS(ALLEXCEPT(Product, Product[Color]))",
    "MAXX(KEEPFILTERS(VALUES(Product[Color])), 1)",
    "CALCULATE(COUNTROWS(Sales), KEEPFILTERS(VALUES(Product[Color])))",
    "SELECTEDVALUE(Product[Color], \"-\") & \"|\" & SELECTEDVALUE('Date'[Year], \"-\")",
    "CALCULATE(SELECTEDVALUE('Date'[Year]), 'Date'[Year] IN {2019})",
    "COUNTROWS(FILTER(ALL(Product), Product[Color] = \"Red\" || Product[Color] = \"Blue\"))",
    "COUNTROWS(TOPN(5, ALL(Product), Product[List Price], DESC, Product[Product], ASC))",
    "COUNTROWS(TOPN(3, VALUES(Product[Color])))",
    "RANKX(ALL(Product[Category]), CALCULATE(SUM(Sales[Extended Amount])), , ASC)",
    "CALCULATE(RANKX(ALL(Product[Category]), CALCULATE(SUM(Sales[Extended Amount])), , DESC, Dense), Product[Category] = \"Accessories\")",
]

# ---- table results (EVALUATE): columns + rows, compared order-independently
TABLES = [
    "SUMMARIZECOLUMNS(Product[Category], \"Sales\", SUM(Sales[Extended Amount]))",
    "SUMMARIZECOLUMNS(Product[Category], Customer[Country-Region], \"n\", COUNTROWS(Sales))",
    "SUMMARIZECOLUMNS(Product[Category], \"n\", COUNTROWS(Sales), \"q\", SUM(Sales[Order Quantity (base)]))",
    "SUMMARIZECOLUMNS('Date'[Year], Product[Category], \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZECOLUMNS(Product[Category], FILTER(ALL(Product[Category]), Product[Category] <> \"Bikes\"), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZECOLUMNS(Product[Category], KEEPFILTERS(FILTER(ALL(Product[Color]), Product[Color] = \"Red\")), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZECOLUMNS(Product[Color], TREATAS({\"Red\", \"Blue\"}, Product[Color]), \"n\", COUNTROWS(Sales))",
    "SUMMARIZECOLUMNS(\"total\", SUM(Sales[Extended Amount]), \"rows\", COUNTROWS(Sales))",
    "SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount]), \"never\", CALCULATE(COUNTROWS(Sales), Product[Color] = \"NoSuchColor\"))",
    "SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"Total\"), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZE(Sales, Product[Category], \"q\", SUM(Sales[Order Quantity (base)]))",
    "SUMMARIZE(Sales, Product[Category], Customer[Country-Region])",
    "SUMMARIZE(Product, Product[Category], Product[Color])",
    "SUMMARIZE(Sales, 'Date'[Year], \"n\", COUNTROWS(Sales), \"m\", MAX(Sales[Unit Price]))",
    "SUMMARIZE(FILTER(Sales, Sales[Order Quantity (base)] > 3), Product[Category], \"n\", COUNTROWS(Sales))",
    "CROSSJOIN(VALUES(Product[Category]), VALUES('Sales Territory'[Group]))",
    "GENERATE(VALUES(Product[Category]), FILTER(VALUES(Product[Color]), CALCULATE(COUNTROWS(Sales)) > 3000))",
    "GENERATE(GENERATESERIES(1, 3), ROW(\"sq\", [Value] * [Value]))",
    "EXCEPT(VALUES(Product[Color]), FILTER(VALUES(Product[Color]), Product[Color] = \"Red\"))",
    "INTERSECT(VALUES(Product[Category]), FILTER(VALUES(Product[Category]), Product[Category] <> \"Bikes\"))",
    "UNION(GENERATESERIES(1, 3), GENERATESERIES(2, 5))",
    "DISTINCT(UNION(GENERATESERIES(1, 3), GENERATESERIES(2, 5)))",
    "DATATABLE(\"a\", INTEGER, \"b\", STRING, {{1, \"x\"}, {2, \"y\"}})",
    "DATATABLE(\"d\", DATETIME, \"v\", DOUBLE, {{\"2024-01-05\", 1.5}, {\"2024-02-10\", 2.5}})",
    "ADDCOLUMNS(VALUES(Product[Category]), \"s\", CALCULATE(SUM(Sales[Extended Amount])), \"n\", CALCULATE(COUNTROWS(Sales)))",
    "SELECTCOLUMNS(Product, \"p\", Product[Product], \"price2\", Product[List Price] * 2)",
    "TOPN(3, SUMMARIZE(Sales, Product[Category], \"s\", SUM(Sales[Extended Amount])), [s], DESC)",
    "TOPN(2, VALUES(Product[Color]), Product[Color], ASC)",
    "FILTER(VALUES(Product[Category]), CALCULATE(SUM(Sales[Extended Amount])) > 5000000)",
    "ALLEXCEPT(Product, Product[Category])",
    "VALUES('Sales Territory'[Group])",
    "DISTINCT(Customer[Country-Region])",
    "ALL(Product[Category], Product[Color])",
    "CALENDAR(DATE(2024,1,30), DATE(2024,2,2))",
    "GENERATESERIES(1, 2, 0.5)",
    "ROW(\"a\", 1, \"b\", \"x\")",
    "VAR t = FILTER(Product, Product[List Price] > 3000) RETURN SELECTCOLUMNS(t, \"p\", Product[Product])",
    "NATURALINNERJOIN(SELECTCOLUMNS(Product, \"ProductKey\", Product[ProductKey], \"c\", Product[Color]), SELECTCOLUMNS(FILTER(Sales, Sales[Order Quantity (base)] > 5), \"ProductKey\", Sales[ProductKey]))",
    "GROUPBY(Product, Product[Category], \"avg\", AVERAGEX(CURRENTGROUP(), Product[List Price]))",
]


def run(dax):
    r = subprocess.run(["dotnet", probe, port, catalog, dax], capture_output=True, text=True, timeout=300)
    if r.returncode or not r.stdout.strip().startswith("["):
        return None, (r.stderr or r.stdout).strip()[-200:]
    return json.loads(r.stdout), None


out = []
for e in cases:
    rows, err = run(f'EVALUATE ROW("v", {e})')
    out.append({"expr": e, "error": err} if err else {"expr": e, "value": rows[0].get("[v]")})
dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval"
(dst / "adventureworks_exprs2.json").write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe), AdventureWorks Sales", "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(out), "scalar cases,", sum("error" in o for o in out), "engine errors")

tout = []
for t in TABLES:
    rows, err = run(f"EVALUATE {t}")
    if err:
        tout.append({"expr": t, "error": err})
        continue
    cols = list(rows[0].keys()) if rows else []
    tout.append({"expr": t, "columns": cols, "rows": [[r[c] for c in cols] for r in rows[:2000]], "total": len(rows)})
(dst / "adventureworks_tables.json").write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe), AdventureWorks Sales", "cases": tout}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(tout), "table cases,", sum("error" in o for o in tout), "engine errors")
