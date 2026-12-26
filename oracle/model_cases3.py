"""Fifth batch of engine-verified model-level cases: window functions, rank, week-based time intelligence, balances, joins, misc table functions.

  uv run python oracle/model_cases3.py <port> <catalog> "<path to dax-probe.dll>"   ->  corpus/eval/adventureworks_exprs3.json, adventureworks_tables3.json
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]
Y = "'Date'[Year]"
CTX = {"all": "{x}", "y2019": "CALCULATE({x}, 'Date'[Year] = 2019)", "y2017": "CALCULATE({x}, 'Date'[Year] = 2017)", "y2021": "CALCULATE({x}, 'Date'[Year] = 2021)"}
cases = []


def add(expr, ctxs=("all", "y2019", "y2017", "y2021")):
    for c in ctxs:
        cases.append(CTX[c].format(x=expr))


REL = f"ALL({Y})"
ORD = f"ORDERBY({Y}, ASC)"
# windows over the years 2017..2021, current row = the year in the filter context
for frm, ft, to, tt in [("1", "ABS", "0", "REL"), ("-1", "REL", "1", "REL"), ("-2", "REL", "0", "REL"), ("0", "REL", "-1", "ABS"), ("2", "ABS", "4", "ABS"), ("-1", "ABS", "-1", "ABS"), ("1", "REL", "2", "REL"), ("-3", "REL", "-1", "REL")]:
    w = f"WINDOW({frm}, {ft}, {to}, {tt}, {REL}, {ORD})"
    add(f"SUMX({w}, {Y})")
    add(f"COUNTROWS({w})")
for k in ["-1", "1", "-2", "2", "0", "-5"]:
    add(f"MAXX(OFFSET({k}, {REL}, {ORD}), {Y})")
for k in ["1", "2", "-1", "-2", "5", "6", "0"]:
    add(f"MAXX(INDEX({k}, {REL}, {ORD}), {Y})")
add(f"MAXX(OFFSET(-1, ALLSELECTED({Y}), {ORD}), {Y})")
add(f"MAXX(OFFSET(-1, ALLSELECTED({Y}), ORDERBY({Y}, DESC)), {Y})")
add(f"MAXX(OFFSET(1, {REL}, ORDERBY(CALCULATE(SUM(Sales[Extended Amount])), DESC)), {Y})")
add(f"SUMX(WINDOW(1, ABS, 0, REL, {REL}, ORDERBY({Y}, ASC)), CALCULATE(SUM(Sales[Extended Amount])))")
add(f"CALCULATE(SUM(Sales[Extended Amount]), OFFSET(-1, {REL}, {ORD}))")
add(f"CALCULATE(SUM(Sales[Extended Amount]), WINDOW(-1, REL, 0, REL, {REL}, {ORD}))")
# rank / rownumber
for tie in ["SKIP", "DENSE"]:
    add(f"RANK({tie}, {REL}, ORDERBY(CALCULATE(SUM(Sales[Extended Amount])), DESC))")
    add(f"RANK({tie}, {REL}, ORDERBY(CALCULATE(SUM(Sales[Extended Amount])), ASC))")
add(f"RANK(SKIP, {REL}, ORDERBY({Y}, DESC))")
add(f"ROWNUMBER({REL}, ORDERBY({Y}, ASC))")
add(f"ROWNUMBER({REL}, ORDERBY({Y}, DESC))")
add(f"ROWNUMBER({REL}, ORDERBY(CALCULATE(SUM(Sales[Extended Amount])), DESC))")
add(f"RANK.EQ(CALCULATE(SUM(Sales[Extended Amount])), CALCULATETABLE(ADDCOLUMNS(VALUES({Y}), \"s\", CALCULATE(SUM(Sales[Extended Amount]))), ALL({Y})), [s])", ("all",))
# partitioned windows: category within year
P = "PARTITIONBY('Product'[Category])"
add(f"MAXX(OFFSET(-1, ALL('Product'[Category], {Y}), ORDERBY({Y}, ASC), , {P}), {Y})", ("all", "y2019"))
add(f"COUNTROWS(WINDOW(1, ABS, 0, REL, ALL('Product'[Category], {Y}), ORDERBY({Y}, ASC), , {P}))", ("all", "y2019"))
# weeks
for fn in ["STARTOFWEEK", "ENDOFWEEK", "PREVIOUSWEEK", "NEXTWEEK", "DATESWTD"]:
    for inner in ["MINX", "MAXX"]:
        cases.append(f"CALCULATE(CALCULATE({inner}(VALUES('Date'[Date]), 'Date'[Date]), {fn}('Date'[Date])), DATESBETWEEN('Date'[Date], DATE(2019,3,13), DATE(2019,3,14)))")
    cases.append(f"CALCULATE(CALCULATE(COUNTROWS(VALUES('Date'[Date])), {fn}('Date'[Date])), DATESBETWEEN('Date'[Date], DATE(2019,3,13), DATE(2019,3,14)))")
cases.append("CALCULATE(TOTALWTD(SUM(Sales[Extended Amount]), 'Date'[Date]), DATESBETWEEN('Date'[Date], DATE(2019,3,13), DATE(2019,3,14)))")
# balances
for fn in ["OPENINGBALANCEMONTH", "CLOSINGBALANCEMONTH", "OPENINGBALANCEQUARTER", "CLOSINGBALANCEQUARTER", "OPENINGBALANCEYEAR", "CLOSINGBALANCEYEAR", "OPENINGBALANCEWEEK", "CLOSINGBALANCEWEEK"]:
    cases.append(f"CALCULATE({fn}(SUM(Sales[Extended Amount]), 'Date'[Date]), DATESBETWEEN('Date'[Date], DATE(2019,2,10), DATE(2019,4,20)))")
    cases.append(f"CALCULATE({fn}(SUM(Sales[Extended Amount]), 'Date'[Date]), 'Date'[Year] = 2019)")
# misc scalar / table
cases += [
    "NETWORKDAYS(DATE(2024,3,1), DATE(2024,3,31))", "NETWORKDAYS(DATE(2024,3,1), DATE(2024,3,31), 11)", "NETWORKDAYS(DATE(2024,3,1), DATE(2024,3,31), 1, {DATE(2024,3,15)})", "NETWORKDAYS(DATE(2024,3,31), DATE(2024,3,1))",
    "COUNTROWS(CALENDARAUTO())", "MINX(CALENDARAUTO(), [Date])", "MAXX(CALENDARAUTO(6), [Date])",
    "CONTAINSROW({1, 2, 3}, 2)", "CONTAINSROW({1, 2, 3}, 5)", "CONTAINSROW(VALUES(Product[Color]), \"Red\")", "\"Red\" IN VALUES(Product[Color])",
    "COUNTROWS(FILTERS(Product[Color]))", "CALCULATE(COUNTROWS(FILTERS(Product[Color])), Product[Color] IN {\"Red\", \"Blue\"})", "COUNTROWS(ALLCROSSFILTERED(Product))", "CALCULATE(COUNTROWS(ALLCROSSFILTERED(Product)), Product[Color] = \"Red\")",
    "FIRSTNONBLANKVALUE('Date'[Year], CALCULATE(SUM(Sales[Extended Amount])))", "LASTNONBLANKVALUE('Date'[Year], CALCULATE(SUM(Sales[Extended Amount])))",
    "IF.EAGER(TRUE(), 1, 2)", "IGNORE(1)", "EVALUATEANDLOG(5)", "ERROR(\"boom\")", "IF(FALSE(), 1, ERROR(\"x\"))", "IFERROR(ERROR(\"x\"), 7)",
    "COUNTROWS(TOPNSKIP(3, 2, ALL(Product[Category]), Product[Category], ASC))", "MAXX(TOPNSKIP(3, 2, ALL(Product[Category]), Product[Category], ASC), 1)",
    "COUNTROWS(SAMPLE(3, ALL(Product[Color]), Product[Color]))", "COUNTROWS(NATURALINNERJOIN(SELECTCOLUMNS(Product, \"ProductKey\", Product[ProductKey], \"c\", Product[Color]), SELECTCOLUMNS(FILTER(Sales, Sales[Order Quantity (base)] > 5), \"ProductKey\", Sales[ProductKey])))",
    "COUNTROWS(NATURALLEFTOUTERJOIN(SELECTCOLUMNS(Product, \"ProductKey\", Product[ProductKey], \"c\", Product[Color]), SELECTCOLUMNS(FILTER(Sales, Sales[Order Quantity (base)] > 50), \"ProductKey\", Sales[ProductKey], \"q\", Sales[Order Quantity (base)])))",
    "TOCSV(DATATABLE(\"a\", INTEGER, \"b\", STRING, {{1, \"x\"}, {2, \"y\"}}))", "TOJSON(DATATABLE(\"a\", INTEGER, \"b\", STRING, {{1, \"x\"}, {2, \"y\"}}))",
    "LOOKUP(1)", "CALCULATE(SELECTEDMEASURENAME())", "ISSELECTEDMEASURE([Sales])", "SELECTEDMEASUREFORMATSTRING()",
    "LINEST.dummy",
    "COUNTROWS(ROLLUPGROUP(Product[Category]))",
    "ISAFTER(2020, 2019)", "ISAFTER(2019, 2020)", "ISONORAFTER(2019, 2019)", "ISAFTER(1, 2, ASC, 5, DESC)",
    "MAXX(ADDMISSINGITEMS(Product[Category], SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount]))), [s])",
    "COUNTROWS(ADDMISSINGITEMS(Product[Category], Product[Color], SUMMARIZECOLUMNS(Product[Category], Product[Color], \"s\", SUM(Sales[Extended Amount])), Product[Category], Product[Color]))",
]
cases = [c for c in cases if "dummy" not in c]
TABLES = [
    f"WINDOW(1, ABS, 0, REL, SUMMARIZE(Sales, {Y}), ORDERBY({Y}, ASC))",
    f"OFFSET(-1, SUMMARIZE(Sales, {Y}), ORDERBY({Y}, ASC))",
    f"INDEX(2, SUMMARIZE(Sales, {Y}), ORDERBY({Y}, ASC))",
    f"ADDCOLUMNS(SUMMARIZE(Sales, {Y}), \"s\", CALCULATE(SUM(Sales[Extended Amount])), \"rank\", RANK(DENSE, ALL({Y}), ORDERBY(CALCULATE(SUM(Sales[Extended Amount])), DESC)))",
    f"ADDCOLUMNS(SUMMARIZE(Sales, {Y}), \"n\", ROWNUMBER(ALL({Y}), ORDERBY({Y}, DESC)))",
    f"ADDCOLUMNS(SUMMARIZE(Sales, {Y}), \"prev\", CALCULATE(SUM(Sales[Extended Amount]), OFFSET(-1, ALL({Y}), ORDERBY({Y}, ASC))), \"run\", CALCULATE(SUM(Sales[Extended Amount]), WINDOW(1, ABS, 0, REL, ALL({Y}), ORDERBY({Y}, ASC))))",
    f"ADDCOLUMNS(SUMMARIZE(Sales, 'Product'[Category], {Y}), \"prev\", CALCULATE(SUM(Sales[Extended Amount]), OFFSET(-1, ALL('Product'[Category], {Y}), ORDERBY({Y}, ASC), , PARTITIONBY('Product'[Category]))))",
    "NATURALINNERJOIN(SELECTCOLUMNS(Product, \"ProductKey\", Product[ProductKey], \"c\", Product[Color]), SELECTCOLUMNS(FILTER(Sales, Sales[Order Quantity (base)] > 5), \"ProductKey\", Sales[ProductKey]))",
    "TOPNSKIP(3, 1, ALL(Product[Category]), Product[Category], ASC)",
    "CALENDARAUTO()",
    "ROLLUP(Product[Category])",
    "SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"IsTotal\"), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZE(Sales, ROLLUP(Product[Category], Product[Color]), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZE(Sales, ROLLUPGROUP(Product[Category], Product[Color]), \"s\", SUM(Sales[Extended Amount]))",
    "SUMMARIZE(Sales, ROLLUP(Product[Category]), \"s\", SUM(Sales[Extended Amount]), \"tot\", ISSUBTOTAL(Product[Category]))",
    "ADDMISSINGITEMS(Product[Category], SUMMARIZECOLUMNS(Product[Category], \"s\", SUM(Sales[Extended Amount])))",
    "FILTERS(Product[Color])",
    "CONTAINSROW(VALUES(Product[Color]), \"Red\")",
    "SAMPLE(2, ALL(Product[Color]), Product[Color])",
]


def run(dax):
    r = subprocess.run(["dotnet", probe, port, catalog, dax], capture_output=True, text=True, timeout=300)
    if r.returncode or not r.stdout.strip().startswith("["):
        return None, (r.stderr or r.stdout).strip()[-200:]
    return json.loads(r.stdout), None


dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval"
out = []
for e in cases:
    rows, err = run(f'EVALUATE ROW("v", {e})')
    out.append({"expr": e, "error": err} if err else {"expr": e, "value": rows[0].get("[v]")})
(dst / "adventureworks_exprs3.json").write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe), AdventureWorks Sales", "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(out), "scalar cases,", sum("error" in o for o in out), "engine errors")
tout = []
for t in TABLES:
    rows, err = run(f"EVALUATE {t}")
    if err:
        tout.append({"expr": t, "error": err})
        continue
    cols = list(rows[0].keys()) if rows else []
    tout.append({"expr": t, "columns": cols, "rows": [[r[c] for c in cols] for r in rows[:2000]], "total": len(rows)})
(dst / "adventureworks_tables3.json").write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe), AdventureWorks Sales", "cases": tout}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(tout), "table cases,", sum("error" in o for o in tout), "engine errors")
